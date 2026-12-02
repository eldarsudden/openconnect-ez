use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub profile_id: Option<String>,
}
impl Settings {
    pub fn validate(&self, profiles: &[crate::profile::Profile]) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        let profile = profiles
            .iter()
            .find(|p| Some(&p.id) == self.profile_id.as_ref())
            .ok_or_else(|| {
                anyhow::anyhow!("Select a saved Batch mode profile for startup connection")
            })?;
        ensure!(
            profile.batch_mode.enabled,
            "Enable Batch mode and save the profile first"
        );
        ensure!(
            profile.remember_password,
            "Save this profile's VPN password in the system keyring before enabling startup connection"
        );
        profile.args()?;
        Ok(())
    }
    pub fn repair(&mut self, profiles: &[crate::profile::Profile]) {
        if self.enabled && self.validate(profiles).is_err() {
            self.enabled = false;
        }
        if !profiles
            .iter()
            .any(|p| Some(&p.id) == self.profile_id.as_ref())
        {
            self.profile_id = None;
        }
    }
}

/// One attempt per application launch, after authorization. Never reconnect
/// automatically after manual actions, auth cancellation or a failed attempt.
pub struct Once {
    pending: Option<String>,
}
impl Once {
    pub fn new(settings: &Settings) -> Self {
        Self {
            pending: settings
                .enabled
                .then(|| settings.profile_id.clone())
                .flatten(),
        }
    }
    pub fn cancel(&mut self) {
        self.pending = None;
    }
    pub fn ready(&mut self, authorized: bool, busy: bool, quitting: bool) -> Option<String> {
        if busy || quitting {
            self.cancel();
        }
        if authorized {
            self.pending.take()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile() -> crate::profile::Profile {
        crate::profile::Profile {
            server: "https://vpn.example.com".into(),
            username: "fixture".into(),
            remember_password: true,
            batch_mode: crate::batch::Settings {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }
    #[test]
    fn startup_waits_for_authorization_and_attempts_only_once() {
        let settings = Settings {
            enabled: true,
            profile_id: Some("fixture-id".into()),
        };
        let mut startup = Once::new(&settings);
        assert_eq!(startup.ready(false, false, false), None);
        assert_eq!(startup.ready(false, false, false), None);
        assert_eq!(
            startup.ready(true, false, false).as_deref(),
            Some("fixture-id")
        );
        assert_eq!(startup.ready(true, false, false), None);
        for (busy, quitting) in [(true, false), (false, true)] {
            let mut startup = Once::new(&settings);
            assert_eq!(startup.ready(false, busy, quitting), None);
            assert_eq!(startup.ready(true, false, false), None);
        }
        let mut startup = Once::new(&settings);
        startup.cancel();
        assert_eq!(startup.ready(true, false, false), None);
    }
    #[test]
    fn only_a_saved_batch_profile_with_keychain_password_can_start() {
        let mut profile = profile();
        let mut settings = Settings {
            enabled: true,
            profile_id: Some(profile.id.clone()),
        };
        settings.validate(&[profile.clone()]).unwrap();
        profile.name = "Renamed".into();
        settings.validate(&[profile.clone()]).unwrap();
        profile.batch_mode.enabled = false;
        assert!(settings.validate(&[profile.clone()]).is_err());
        settings.repair(&[profile.clone()]);
        assert!(!settings.enabled);
        profile.batch_mode.enabled = true;
        profile.remember_password = false;
        settings.enabled = true;
        assert!(settings.validate(&[profile]).is_err());
        settings.repair(&[]);
        assert!(!settings.enabled && settings.profile_id.is_none());
        let legacy: crate::config::Config = serde_json::from_str("{}").unwrap();
        assert!(!legacy.auto_connect.enabled);
    }
}
