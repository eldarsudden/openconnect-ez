use crate::{
    auth_event::{self, AuthEvent, Request, SecretKind},
    check, ffi,
};
use anyhow::{Context, Result, bail, ensure};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null_mut;
use zeroize::Zeroizing;

const MAX_REPLY: usize = 4096;

pub struct State {
    pub vpn: *mut ffi::Vpn,
    username: Option<String>,
    group: Option<String>,
    group_sent: bool,
    empty_forms: u8,
    accepted: Vec<(String, c_int, String)>,
    token: String,
    sequence: u32,
}

impl State {
    pub fn new(username: Option<String>, group: Option<String>, token: String) -> Self {
        Self {
            vpn: null_mut(),
            username,
            group,
            group_sent: false,
            empty_forms: 0,
            accepted: Vec::new(),
            token,
            sequence: 0,
        }
    }

    /// The form fields and choice strings are borrowed from the callback.
    unsafe fn process_form(&mut self, form: &ffi::Form) -> Result<c_int> {
        ensure!(!form.id.is_null(), "Missing authentication form identifier");
        // SAFETY: libopenconnect owns all pointers for this callback's lifetime.
        unsafe {
            let form_id = text(form.id);
            let vpn_form = form_id != "openssl_ui" && !form_id.starts_with("openconnect_");
            let mut context = None;
            for line in [form.banner, form.error, form.message] {
                if !line.is_null() {
                    let line = clean_text(&text(line), true);
                    if let Some(last) = line
                        .lines()
                        .rev()
                        .map(str::trim)
                        .find(|line| !line.is_empty())
                    {
                        context = Some(bounded(last, 256));
                    }
                    eprintln!("{line}");
                }
            }

            if !form.group.is_null() {
                let first = self.group.clone();
                self.group = Some(self.select(form.group, first.as_deref(), &mut context)?);
                if !self.group_sent {
                    self.group_sent = true;
                    return Ok(ffi::FORM_NEW_GROUP);
                }
            }

            let mut field = form.fields;
            let mut empty = true;
            while let Some(option) = field.as_ref() {
                let current = field;
                field = option.next;
                if option.flags & ffi::FORM_IGNORE != 0 || current == form.group.cast() {
                    continue;
                }
                match option.kind {
                    ffi::FORM_HIDDEN => continue,
                    ffi::FORM_SELECT => {
                        self.select(current.cast(), None, &mut context)?;
                    }
                    ffi::FORM_TEXT | ffi::FORM_PASSWORD => {
                        let name = text(option.name).to_ascii_lowercase();
                        let username = vpn_form
                            && option.kind == ffi::FORM_TEXT
                            && (name.starts_with("user") || name.starts_with("uname"));
                        if let Some(value) = self.username.as_deref().filter(|_| username) {
                            set_value(current, &CString::new(value)?)?;
                        } else {
                            let label = label(option.label, option.name);
                            let request = if option.kind == ffi::FORM_PASSWORD {
                                Request::Secret {
                                    label: label.clone(),
                                    context: context.take(),
                                    kind: if !vpn_form {
                                        SecretKind::ClientCertificate
                                    } else if option.flags & ffi::FORM_SECOND_AUTH != 0 {
                                        SecretKind::Additional
                                    } else {
                                        SecretKind::Vpn
                                    },
                                }
                            } else {
                                Request::Text {
                                    label: label.clone(),
                                    context: context.take(),
                                }
                            };
                            let reply = self.reply(&label, request)?;
                            set_value(current, CStr::from_bytes_with_nul(&reply)?)?;
                        }
                    }
                    // If the library has configured a token provider, it owns
                    // that field. Password-style OTP prompts still use manual input.
                    ffi::FORM_TOKEN => {}
                    _ => bail!("The VPN gateway requested an unsupported sign-in field"),
                }
                empty = false;
            }
            self.empty_forms = if empty { self.empty_forms + 1 } else { 0 };
            ensure!(
                self.empty_forms < 3,
                "VPN gateway repeated an empty authentication form"
            );
        }
        Ok(ffi::FORM_OK)
    }

    fn validate(&mut self, reason: *const c_char) -> Result<c_int> {
        // SAFETY: the callback borrows these strings from the live session.
        unsafe {
            let host = text(ffi::openconnect_get_dnsname(self.vpn));
            let fingerprint = text(ffi::openconnect_get_peer_cert_hash(self.vpn));
            ensure!(
                !host.is_empty() && !fingerprint.is_empty(),
                "Missing server certificate identity"
            );
            let port = ffi::openconnect_get_port(self.vpn);
            if self
                .accepted
                .iter()
                .any(|(accepted_host, accepted_port, hash)| {
                    accepted_host.eq_ignore_ascii_case(&host)
                        && *accepted_port == port
                        && hash == &fingerprint
                })
            {
                return Ok(0);
            }
            ensure!(host.len() <= 1024, "Invalid server certificate hostname");
            let reason = bounded(&clean_text(&text(reason), false), 512);
            let fingerprint_display = bounded(&clean_text(&fingerprint, false), 256);
            eprintln!(
                "Certificate from VPN server \"{}\" failed verification.\nReason: {reason}\nFingerprint: {fingerprint_display}",
                clean_text(&host, false),
            );
            let reply = self.reply(
                "Confirm the server certificate",
                Request::Certificate {
                    host: host.clone(),
                    port,
                    reason,
                    fingerprint: fingerprint_display,
                },
            )?;
            if CStr::from_bytes_with_nul(&reply)? == c"yes" {
                self.accepted.push((host, port, fingerprint));
                Ok(0)
            } else {
                Ok(-1)
            }
        }
    }

    unsafe fn select(
        &mut self,
        option: *mut ffi::Select,
        preferred: Option<&str>,
        context: &mut Option<String>,
    ) -> Result<String> {
        // SAFETY: this is a SELECT field and its choice records belong to the form.
        let (label, choices) = unsafe {
            let count = usize::try_from((*option).count)?;
            ensure!((1..=256).contains(&count), "Invalid number of VPN choices");
            let field = &(*option).field;
            let choices = std::slice::from_raw_parts((*option).choices, count)
                .iter()
                .map(|choice| (text((**choice).name), text((**choice).label)))
                .collect::<Vec<_>>();
            (label(field.label, field.name), choices)
        };
        let choice = match preferred.and_then(|value| find_choice(&choices, value)) {
            Some(choice) => choice,
            None if choices.len() == 1 => &choices[0],
            None => {
                let display = choices
                    .iter()
                    .map(|(name, label)| {
                        let value = if label.trim().is_empty() { name } else { label };
                        bounded(&clean_text(value, false), 120)
                    })
                    .collect();
                let reply = self.reply(
                    &label,
                    Request::Choice {
                        label: label.clone(),
                        context: context.take(),
                        choices: display,
                    },
                )?;
                let index = CStr::from_bytes_with_nul(&reply)?
                    .to_str()?
                    .parse::<usize>()?;
                choices.get(index).context("Invalid VPN choice")?
            }
        };
        // SAFETY: this is the same SELECT field that supplied the chosen name.
        unsafe { set_value(option.cast(), &CString::new(choice.0.as_str())?)? };
        Ok(choice.0.clone())
    }

    fn reply(&mut self, label: &str, request: Request) -> Result<Zeroizing<Vec<u8>>> {
        self.sequence = self.sequence.wrapping_add(1);
        let frame = self.frame(Some(request))?;
        let reply = terminal_reply(label, &frame);
        let mut output = std::io::stderr().lock();
        output.write_all(&self.frame(None)?)?;
        output.flush()?;
        reply
    }

    fn frame(&self, request: Option<Request>) -> Result<Vec<u8>> {
        let event = serde_json::to_vec(&AuthEvent {
            sequence: self.sequence,
            request,
        })?;
        ensure!(
            event.len() + auth_event::RECORD_PREFIX.len() <= auth_event::MAX_RECORD,
            "The authentication request is too large"
        );
        let mut frame = format!("\x1eOC_EZ_{}:", self.token).into_bytes();
        frame.extend_from_slice(auth_event::RECORD_PREFIX);
        frame.extend_from_slice(&event);
        frame.push(0x1f);
        Ok(frame)
    }
}

pub unsafe extern "C" fn form(context: *mut c_void, form: *mut ffi::Form) -> c_int {
    callback(ffi::FORM_CANCELLED, || {
        // SAFETY: the worker registered its live State and the library supplied
        // a form valid until this function returns.
        unsafe { (&mut *context.cast::<State>()).process_form(&*form) }
    })
}

pub unsafe extern "C" fn certificate(context: *mut c_void, reason: *const c_char) -> c_int {
    callback(-1, || {
        // SAFETY: the same session owns both the context and the reason string.
        unsafe { (&mut *context.cast::<State>()).validate(reason) }
    })
}

fn callback(failure: c_int, run: impl FnOnce() -> Result<c_int>) -> c_int {
    catch_unwind(AssertUnwindSafe(|| match run() {
        Ok(value) => value,
        Err(error) => {
            // SAFETY: the cancellation query reads only process-local state.
            if unsafe { ffi::ez_cancelled() } == 0 {
                eprintln!("{error:#}");
            }
            failure
        }
    }))
    .unwrap_or(failure)
}

unsafe fn text(value: *const c_char) -> String {
    if value.is_null() {
        return String::new();
    }
    // SAFETY: the caller supplies a library-owned, terminated C string.
    unsafe { CStr::from_ptr(value).to_string_lossy().into_owned() }
}

pub fn clean_text(value: &str, multiline: bool) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_control() && !(multiline && matches!(c, '\n' | '\r' | '\t')) {
                '?'
            } else {
                c
            }
        })
        .collect()
}

unsafe fn label(label: *const c_char, name: *const c_char) -> String {
    // SAFETY: the field strings are valid during the callback.
    let (label, name) = unsafe { (text(label), text(name)) };
    let value = if label.trim().is_empty() {
        format!("{}:", name.trim())
    } else {
        label.trim().to_owned()
    };
    bounded(&clean_text(&value, false), 256)
}

fn bounded(value: &str, limit: usize) -> String {
    if let Some((end, _)) = value.char_indices().nth(limit) {
        format!("{}…", &value[..end])
    } else {
        value.to_owned()
    }
}

unsafe fn set_value(field: *mut ffi::Field, value: &CStr) -> Result<()> {
    // SAFETY: libopenconnect copies the value or selects a library-owned name.
    check(
        unsafe { ffi::openconnect_set_option_value(field, value.as_ptr()) },
        "Set authentication response",
    )
}

fn find_choice<'a>(choices: &'a [(String, String)], answer: &str) -> Option<&'a (String, String)> {
    if let Some(exact) = choices.iter().find(|(name, _)| name == answer) {
        return Some(exact);
    }
    let answer = answer.to_lowercase();
    if answer.is_empty() {
        return None;
    }
    if let Some(exact) = choices
        .iter()
        .find(|(_, label)| label.to_lowercase() == answer)
    {
        return Some(exact);
    }
    let mut candidates = choices
        .iter()
        .filter(|(_, label)| label.to_lowercase().starts_with(&answer));
    let choice = candidates.next()?;
    candidates.next().is_none().then_some(choice)
}

fn terminal_reply(prompt: &str, frame: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let prompt = CString::new(format!("{prompt} "))?;
    let mut reply = Zeroizing::new(vec![0u8; MAX_REPLY + 1]);
    // SAFETY: the C bridge writes no more than MAX_REPLY bytes into the buffer.
    let length = unsafe {
        ffi::ez_terminal_reply(
            prompt.as_ptr(),
            frame.as_ptr(),
            frame.len(),
            reply.as_mut_ptr().cast(),
            MAX_REPLY as c_int,
        )
    };
    ensure!(
        length >= 0,
        "Authentication input was interrupted or unreadable"
    );
    let length = length as usize;
    let value =
        std::str::from_utf8(&reply[..length]).context("Authentication input must be UTF-8")?;
    ensure!(
        !value.chars().any(char::is_control),
        "Authentication input must be a single line"
    );
    reply[length] = 0;
    reply.truncate(length + 1);
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_choices_match_exact_or_unambiguous_labels() {
        let choices = vec![
            ("one".into(), "Users".into()),
            ("two".into(), "Users MFA".into()),
        ];
        assert_eq!(find_choice(&choices, "users"), Some(&choices[0]));
        assert_eq!(find_choice(&choices, "Users M"), Some(&choices[1]));
        assert_eq!(find_choice(&choices, "User"), None);
    }

    #[test]
    fn gateway_text_cannot_emit_terminal_controls() {
        assert_eq!(
            clean_text("Привет\x1e\x1f\x1b\nVPN", true),
            "Привет???\nVPN"
        );
        assert_eq!(clean_text("VPN\nPassword:", false), "VPN?Password:");
    }

    #[test]
    fn form_callback_sets_the_profile_username_through_libopenconnect() {
        let mut state = State::new(Some("пользователь".into()), None, "test".into());
        let mut username = ffi::Field {
            next: null_mut(),
            kind: ffi::FORM_TEXT,
            name: c"username".as_ptr(),
            label: c"Username:".as_ptr(),
            value: std::ptr::null(),
            flags: 0,
            reserved: null_mut(),
        };
        let mut auth_form = ffi::Form {
            banner: std::ptr::null(),
            message: std::ptr::null(),
            error: std::ptr::null(),
            id: c"main".as_ptr(),
            method: c"POST".as_ptr(),
            action: c"/".as_ptr(),
            fields: &mut username,
            group: null_mut(),
            group_selection: -1,
        };
        // SAFETY: all fields and strings stay valid for the callback. The
        // value allocated by the library is freed after the assertion data
        // has been copied out.
        let (result, value) = unsafe {
            let result = form(std::ptr::from_mut(&mut state).cast(), &mut auth_form);
            let value = text(username.value);
            libc::free(username.value.cast_mut().cast());
            (result, value)
        };
        assert_eq!(result, ffi::FORM_OK);
        assert_eq!(value, "пользователь");
    }
}
