use crate::profile::Profile;
use anyhow::{Context, Result, bail};
#[cfg(target_os = "macos")]
#[path = "platform/password_macos.rs"]
mod store;
#[cfg(target_os = "linux")]
#[path = "platform/password_linux.rs"]
mod store;
#[cfg(windows)]
#[path = "platform/password_windows.rs"]
mod store;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

const SERVICE: &str = "net.openconnect-ez.gui.vpn-password";

#[derive(Serialize, Deserialize)]
struct Credential {
    server: String,
    username: String,
    authgroup: String,
    protocol: String,
    password: String,
}

impl Drop for Credential {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

pub fn remove(id: &str) -> Result<()> {
    store::remove(SERVICE, id)
}

pub fn save(profile: &mut Profile) -> Result<()> {
    if !profile.password_changed {
        return Ok(());
    }
    if profile.remember_password {
        if profile.password.is_empty() || profile.password.chars().any(char::is_control) {
            bail!(
                "Enter a single-line VPN password for profile ‘{}’",
                profile.name
            );
        }
        profile
            .args()
            .context("Set this profile's VPN login details before saving its password")?;
        let credential = Credential {
            server: profile.server.trim().into(),
            username: profile.username.clone(),
            authgroup: profile.authgroup.clone(),
            protocol: profile.protocol.clone(),
            password: profile.password.to_string(),
        };
        let bytes = Zeroizing::new(serde_json::to_vec(&credential)?);
        store::set(SERVICE, &profile.id, &bytes)
            .context("Cannot save the VPN password in the system credential store")?;
    } else {
        remove(&profile.id)?;
    }
    if profile.remember_password {
        profile.password.zeroize();
    }
    profile.password_changed = false;
    Ok(())
}

pub fn load(profile: &Profile) -> Result<Zeroizing<String>> {
    let bytes = Zeroizing::new(
        store::get(SERVICE, &profile.id)
            .context("Cannot read the saved VPN password from the system credential store")?,
    );
    let mut credential: Credential = serde_json::from_slice(&bytes)
        .context("The credential store credential has an unsupported format")?;
    validate_binding(profile, &credential)?;
    Ok(Zeroizing::new(std::mem::take(&mut credential.password)))
}

fn validate_binding(profile: &Profile, credential: &Credential) -> Result<()> {
    if profile.server.trim() != credential.server
        || profile.username != credential.username
        || profile.authgroup != credential.authgroup
        || profile.protocol != credential.protocol
    {
        bail!("This profile's login settings changed. Enter and save its VPN password again.");
    }
    Ok(())
}

pub fn smoke_check() -> Result<()> {
    let mut profile = Profile {
        server: "https://keychain-test.invalid".into(),
        username: "fixture".into(),
        remember_password: true,
        password: Zeroizing::new("disposable-credential-fixture".into()),
        password_changed: true,
        ..Profile::default()
    };
    let result = (|| -> Result<()> {
        save(&mut profile)?;
        if load(&profile)?.as_str() != "disposable-credential-fixture" {
            bail!("credential store round-trip mismatch");
        }
        profile.remember_password = false;
        profile.password = Zeroizing::new("temporary-memory-only-fixture".into());
        profile.password_changed = true;
        save(&mut profile)?;
        if profile.password.as_str() != "temporary-memory-only-fixture"
            || store::get(SERVICE, &profile.id).is_ok()
        {
            bail!("The unsaved password must stay only in memory after credential store removal");
        }
        Ok(())
    })();
    let cleanup = remove(&profile.id);
    result?;
    cleanup?;
    if store::get(SERVICE, &profile.id).is_ok() {
        bail!("Disposable credential store fixture was not deleted");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_password_cannot_follow_a_profile_to_a_different_server_or_user() {
        let mut profile = Profile {
            server: "https://vpn.example.com".into(),
            username: "alice".into(),
            ..Profile::default()
        };
        let credential = Credential {
            server: profile.server.clone(),
            username: profile.username.clone(),
            authgroup: profile.authgroup.clone(),
            protocol: profile.protocol.clone(),
            password: "fixture".into(),
        };
        assert!(validate_binding(&profile, &credential).is_ok());
        profile.name = "Renamed profile".into();
        assert!(validate_binding(&profile, &credential).is_ok());
        profile.server = "https://other.example.com".into();
        assert!(validate_binding(&profile, &credential).is_err());
        profile.server = credential.server.clone();
        profile.username = "bob".into();
        assert!(validate_binding(&profile, &credential).is_err());
    }

    #[test]
    fn profile_json_contains_login_preferences_but_no_password() {
        let profile = Profile {
            username: "alice".into(),
            authgroup: "staff".into(),
            remember_password: true,
            password: Zeroizing::new("do-not-serialize".into()),
            password_changed: true,
            ..Profile::default()
        };
        let json = serde_json::to_string(&profile).unwrap();
        assert!(json.contains("alice") && json.contains("staff"));
        assert!(!json.contains("do-not-serialize") && !json.contains("password_changed"));
        let loaded: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.id, profile.id);
        assert!(loaded.password.is_empty());
    }
}
