use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub password_prompt: String,
    pub otp_prompt: String,
    pub otp_message: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            password_prompt: "Password:".into(),
            otp_prompt: "Response:".into(),
            otp_message: String::new(),
        }
    }
}

fn normalized(text: &str) -> String {
    text.trim().to_lowercase()
}

fn current_prompt(screen: &str) -> String {
    normalized(screen.trim_end().lines().last().unwrap_or_default())
}

fn reserved_password_label(label: &str) -> bool {
    let label = normalized(label);
    label.split(|c: char| !c.is_alphanumeric()).any(|word| {
        matches!(
            word,
            "otp"
                | "token"
                | "tokencode"
                | "passcode"
                | "verification"
                | "secondary"
                | "second"
                | "challenge"
                | "pin"
                | "sudo"
                | "administrator"
                | "password2"
                | "\u{43f}\u{430}\u{440}\u{43e}\u{43b}\u{44c}2"
                | "\u{43e}\u{434}\u{43d}\u{43e}\u{440}\u{430}\u{437}\u{43e}\u{432}\u{44b}\u{439}"
                | "\u{43a}\u{43e}\u{434}"
        )
    }) || label.contains("one-time")
        || label.contains("new password")
        || label.contains("confirm password")
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        for (name, value) in [
            ("Password", &self.password_prompt),
            ("OTP", &self.otp_prompt),
        ] {
            if value.trim().is_empty()
                || value.chars().count() > 100
                || value.chars().any(char::is_control)
            {
                bail!(
                    "Batch mode: {name} prompt must be a complete single-line label (up to 100 characters)"
                );
            }
        }
        if normalized(&self.password_prompt) == normalized(&self.otp_prompt) {
            bail!(
                "Batch mode: password and OTP prompts must differ; identical labels are ambiguous"
            );
        }
        if self.otp_message.chars().count() > 100 || self.otp_message.chars().any(char::is_control)
        {
            bail!("Batch mode: OTP message must be a single line (up to 100 characters), or empty");
        }
        if reserved_password_label(&self.password_prompt) {
            bail!(
                "Batch mode: the password prompt must not be an OTP, PIN or administrator prompt"
            );
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    None,
    PasswordSent,
    OtpRequired,
}

/// One primary-password attempt per session. OTP and all unknown prompts remain
/// interactive. No password is passed in argv, environment, config files or logs.
pub struct Login {
    settings: Settings,
    password: Option<Zeroizing<String>>,
    otp_active: bool,
    answered_otp_screen: Option<String>,
}

impl Login {
    pub fn for_profile(profile: &crate::profile::Profile) -> Result<Option<Self>> {
        if !profile.batch_mode.enabled {
            return Ok(None);
        }
        profile.batch_mode.validate()?;
        let password = if !profile.password.is_empty() {
            Zeroizing::new(profile.password.to_string())
        } else if profile.remember_password {
            crate::credentials::load(profile)?
        } else {
            bail!("Batch mode: enter a VPN password or enable saving it in the system keyring");
        };
        Ok(Some(Self::new(profile.batch_mode.clone(), password)?))
    }

    pub fn new(settings: Settings, password: Zeroizing<String>) -> Result<Self> {
        settings.validate()?;
        if password.is_empty() || password.chars().any(char::is_control) {
            bail!("Batch mode: enter a single-line VPN password");
        }
        Ok(Self {
            settings,
            password: Some(password),
            otp_active: false,
            answered_otp_screen: None,
        })
    }

    pub fn advance(
        &mut self,
        screen: &str,
        send_if_hidden: impl FnOnce(&str) -> Result<bool>,
    ) -> Result<Event> {
        let prompt = current_prompt(screen);
        if self.is_otp_prompt(screen) {
            if self.answered_otp_screen.as_deref() == Some(screen) {
                return Ok(Event::None);
            }
            if !self.otp_active {
                self.otp_active = true;
                return Ok(Event::OtpRequired);
            }
            return Ok(Event::None);
        }
        self.otp_active = false;
        if prompt != normalized(&self.settings.password_prompt) || reserved_password_label(&prompt)
        {
            return Ok(Event::None);
        }
        let Some(password) = &self.password else {
            return Ok(Event::None);
        };
        match send_if_hidden(password) {
            Ok(false) => Ok(Event::None), // Echo may not yet be off: wait, never queue a secret early.
            Ok(true) => {
                self.password = None;
                Ok(Event::PasswordSent)
            }
            Err(error) => {
                self.password = None;
                Err(error)
            } // Do not retry an uncertain write.
        }
    }

    pub fn is_otp_prompt(&self, screen: &str) -> bool {
        let mut lines = screen
            .lines()
            .rev()
            .map(str::trim)
            .filter(|line| !line.is_empty());
        if lines.next().map(normalized).as_deref()
            != Some(normalized(&self.settings.otp_prompt).as_str())
        {
            return false;
        }
        let message = normalized(&self.settings.otp_message);
        message.is_empty() || lines.next().map(normalized).as_deref() == Some(message.as_str())
    }
    pub fn manual_response(&mut self, screen: &str) {
        if self.is_otp_prompt(screen) {
            self.answered_otp_screen = Some(screen.to_owned());
            self.otp_active = false;
            return;
        }
        let prompt = current_prompt(screen);
        // sudo is an earlier, independent step. Answering its fixed prompt must
        // not cancel the VPN password still waiting for the configured label.
        if prompt != normalized(crate::session::ADMINISTRATOR_PROMPT) {
            self.password = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login() -> Login {
        Login::new(
            Settings {
                enabled: true,
                ..Settings::default()
            },
            Zeroizing::new("fixture-password".into()),
        )
        .unwrap()
    }

    #[test]
    fn exact_password_only_once_and_only_after_echo_is_off() {
        let mut login = login();
        for prompt in [
            "macOS administrator password:",
            "Password: unexpected",
            "Response:",
            "OTP:",
            "Verification code:",
            "New Password:",
            "Unknown:",
        ] {
            let event = login
                .advance(prompt, |_| panic!("No secret may be sent to {prompt}"))
                .unwrap();
            assert_ne!(event, Event::PasswordSent);
        }
        assert_eq!(
            login.advance("Password:", |_| Ok(false)).unwrap(),
            Event::None
        );
        assert_eq!(
            login
                .advance("Password:", |password| {
                    assert_eq!(password, "fixture-password");
                    Ok(true)
                })
                .unwrap(),
            Event::PasswordSent
        );
        assert_eq!(
            login
                .advance("Login failed\nPassword:", |_| panic!(
                    "Never retry a password automatically"
                ))
                .unwrap(),
            Event::None
        );
    }

    #[test]
    fn otp_instruction_then_response_prompt_opens_only_one_dialog() {
        let mut login = Login::new(
            Settings {
                enabled: true,
                otp_message: "Введите OTP-код".into(),
                ..Default::default()
            },
            Zeroizing::new("fixture-password".into()),
        )
        .unwrap();
        let mut terminal = crate::session_log::SessionLog::new();
        terminal.process(b"Password:");
        assert_eq!(
            login
                .advance(&terminal.screen().contents(), |_| Ok(true))
                .unwrap(),
            Event::PasswordSent
        );
        for chunk in [
            "\r\nPOST https://vpn.example.com/\r\n",
            "Введите OTP-код\r\n",
            "Res",
            "ponse",
        ] {
            terminal.process(chunk.as_bytes());
            assert_eq!(
                login
                    .advance(&terminal.screen().contents(), |_| panic!(
                        "Never send the VPN password to an OTP request"
                    ))
                    .unwrap(),
                Event::None
            );
        }
        terminal.process(b": ");
        let screen = terminal.screen().contents();
        assert_eq!(
            login
                .advance(&screen, |_| panic!("OTP stays manual"))
                .unwrap(),
            Event::OtpRequired
        );
        assert_eq!(
            login
                .advance(&screen, |_| panic!("No duplicate response"))
                .unwrap(),
            Event::None
        );
    }

    #[test]
    fn optional_otp_message_rejects_other_response_requests_and_stale_context() {
        let settings = Settings {
            enabled: true,
            otp_message: "Введите OTP-код".into(),
            ..Default::default()
        };
        let mut login = Login::new(settings.clone(), Zeroizing::new("fixture".into())).unwrap();
        for screen in [
            "Response:",
            "Введите новый пароль\nResponse:",
            "Введите OTP-код\nResponse:\nВведите новый пароль\nResponse:",
            "Введите OTP-код\nResponse:\nResponse:",
        ] {
            assert!(!login.is_otp_prompt(screen));
            assert_eq!(
                login
                    .advance(screen, |_| panic!("No automatic response"))
                    .unwrap(),
                Event::None
            );
        }
        let screen = "  вВеДиТе otp-КоД  \n\n Response: ";
        assert!(login.is_otp_prompt(screen));
        assert_eq!(
            login
                .advance(screen, |_| panic!("OTP stays manual"))
                .unwrap(),
            Event::OtpRequired
        );
        login.manual_response(screen);
        assert_eq!(
            login
                .advance(screen, |_| panic!("No duplicate response"))
                .unwrap(),
            Event::None
        );
        assert!(!login.is_otp_prompt(&format!("{screen}\nResponse:")));
        let mut next = Login::new(settings.clone(), Zeroizing::new("fixture".into())).unwrap();
        assert_eq!(
            next.advance("Response:", |_| panic!("No context in a new session"))
                .unwrap(),
            Event::None
        );
        // An unfamiliar Response is a manual request, not proof of OTP.
        next.manual_response("Введите новый пароль\nResponse:");
        assert_eq!(
            next.advance("Password:", |_| panic!(
                "Manual unknown response disarms the password"
            ))
            .unwrap(),
            Event::None
        );
        let legacy: Settings =
            serde_json::from_str(r#"{"enabled":true,"otp_prompt":"Response:"}"#).unwrap();
        assert!(legacy.otp_message.is_empty());
        let legacy = Login::new(legacy, Zeroizing::new("fixture".into())).unwrap();
        assert!(legacy.is_otp_prompt("Response:"));
        for message in ["line one\nline two".to_owned(), "x".repeat(101)] {
            assert!(
                Settings {
                    otp_message: message,
                    ..settings.clone()
                }
                .validate()
                .is_err()
            );
        }
    }

    #[test]
    fn fragmented_terminal_output_and_otp_stay_interactive() {
        let mut login = login();
        let mut terminal = crate::session_log::SessionLog::new();
        let mut sent = 0;
        let mut otp = 0;
        for byte in "Подключение\r\n\x1b[32mPassword:\x1b[0m\r\nResponse:".as_bytes() {
            terminal.process(&[*byte]);
            if login
                .advance(&terminal.screen().contents(), |_| {
                    sent += 1;
                    Ok(true)
                })
                .unwrap()
                == Event::OtpRequired
            {
                otp += 1;
            }
        }
        assert_eq!((sent, otp), (1, 1));
    }

    #[test]
    fn custom_prompts_and_ambiguous_configuration() {
        let mut settings = Settings {
            enabled: true,
            password_prompt: "VPN login password:".into(),
            otp_prompt: "Enter OTP code:".into(),
            otp_message: String::new(),
        };
        let mut login = Login::new(settings.clone(), Zeroizing::new("fixture".into())).unwrap();
        assert_eq!(
            login
                .advance("Enter OTP code:", |_| panic!("OTP stays manual"))
                .unwrap(),
            Event::OtpRequired
        );
        assert_eq!(
            login.advance("VPN login password:", |_| Ok(true)).unwrap(),
            Event::PasswordSent
        );
        settings.otp_prompt = " vpn LOGIN password: ".into();
        assert!(settings.validate().is_err());
        for prompt in [
            "OTP:",
            "PIN:",
            "macOS administrator password:",
            "Password2:",
            "New password:",
        ] {
            settings.password_prompt = prompt.into();
            assert!(settings.validate().is_err());
        }
        let profile: crate::profile::Profile = serde_json::from_str("{}").unwrap();
        assert!(!profile.batch_mode.enabled);
        assert!(Login::for_profile(&profile).unwrap().is_none());
    }

    #[test]
    fn profile_roundtrip_keeps_prompt_settings_but_never_the_password() {
        let profile = crate::profile::Profile {
            server: "https://vpn.example.com".into(),
            username: "fixture-user".into(),
            authgroup: "fixture-group".into(),
            password: Zeroizing::new("fixture-secret-not-for-json".into()),
            batch_mode: Settings {
                enabled: true,
                password_prompt: "VPN password:".into(),
                otp_prompt: "OTP code:".into(),
                otp_message: "Enter your token".into(),
            },
            ..Default::default()
        };
        let json = serde_json::to_string(&profile).unwrap();
        assert!(!json.contains("fixture-secret-not-for-json"));
        let restored: crate::profile::Profile = serde_json::from_str(&json).unwrap();
        assert!(restored.batch_mode.enabled);
        assert_eq!(restored.batch_mode.password_prompt, "VPN password:");
        assert_eq!(restored.batch_mode.otp_prompt, "OTP code:");
        assert_eq!(restored.batch_mode.otp_message, "Enter your token");
        assert!(restored.password.is_empty());
        assert_eq!(
            restored.args().unwrap(),
            vec![
                "--protocol=anyconnect",
                "--user=fixture-user",
                "--authgroup=fixture-group",
                "--",
                "https://vpn.example.com",
            ]
        );
    }

    #[test]
    fn otp_dialog_reopens_only_after_a_new_server_request() {
        let mut login = login();
        let screen = "Password:\nResponse:";
        assert_eq!(
            login
                .advance(screen, |_| panic!("OTP stays manual"))
                .unwrap(),
            Event::OtpRequired
        );
        login.manual_response(screen);
        assert_eq!(
            login
                .advance(screen, |_| panic!("No duplicate response"))
                .unwrap(),
            Event::None
        );
        assert_eq!(
            login
                .advance("Password:\nResponse:\nInvalid OTP\nResponse:", |_| panic!(
                    "OTP stays manual"
                ))
                .unwrap(),
            Event::OtpRequired
        );
    }

    #[test]
    fn manual_administrator_response_preserves_the_pending_vpn_password() {
        let mut login = login();
        let screen = "macOS administrator password: ";
        assert_eq!(
            login
                .advance(screen, |_| panic!("Never send VPN credentials to sudo"))
                .unwrap(),
            Event::None
        );
        login.manual_response(screen);
        assert_eq!(
            login
                .advance("Password:", |password| {
                    assert_eq!(password, "fixture-password");
                    Ok(true)
                })
                .unwrap(),
            Event::PasswordSent
        );
    }

    #[test]
    fn uncertain_write_or_manual_password_response_disarms_automatic_entry() {
        let mut login = login();
        assert!(
            login
                .advance("Password:", |_| bail!("fixture write failure"))
                .is_err()
        );
        assert_eq!(
            login
                .advance("Password:", |_| panic!("No duplicate write"))
                .unwrap(),
            Event::None
        );
        let mut login = self::login();
        login.manual_response("Password:");
        assert_eq!(
            login
                .advance("Password:", |_| panic!("User already answered"))
                .unwrap(),
            Event::None
        );
    }
}
