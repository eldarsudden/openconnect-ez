use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const PROTOCOLS: &[(&str, &str)] = &[
    ("anyconnect", "Cisco AnyConnect"),
    ("gp", "Palo Alto GlobalProtect"),
    ("pulse", "Ivanti / Pulse Connect Secure"),
    ("nc", "Juniper Network Connect"),
    ("fortinet", "Fortinet FortiGate"),
    ("f5", "F5 BIG-IP"),
    ("array", "Array Networks"),
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub server: String,
    pub protocol: String,
    pub username: String,
    pub authgroup: String,
    pub certificate: String,
    pub private_key: String,
    pub ca_file: String,
    pub network: crate::network::Network,
    pub batch_mode: crate::batch::Settings,
    pub disable_dtls: bool,
    pub always_trust_certificate: bool,
    pub remember_password: bool,
    #[serde(skip)]
    pub password: zeroize::Zeroizing<String>,
    #[serde(skip)]
    pub password_changed: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "New connection".into(),
            server: String::new(),
            protocol: "anyconnect".into(),
            username: String::new(),
            authgroup: String::new(),
            certificate: String::new(),
            private_key: String::new(),
            ca_file: String::new(),
            network: crate::network::Network::default(),
            batch_mode: crate::batch::Settings::default(),
            disable_dtls: false,
            always_trust_certificate: false,
            remember_password: false,
            password: zeroize::Zeroizing::new(String::new()),
            password_changed: false,
        }
    }
}

impl Profile {
    /// Each option is one argv item. Never interpolate profile data into a shell.
    pub fn args(&self) -> Result<Vec<String>> {
        if self.name.trim().is_empty() {
            bail!("Enter a profile name");
        }
        if !PROTOCOLS.iter().any(|(id, _)| *id == self.protocol) {
            bail!("Unsupported VPN protocol");
        }
        let server = self.server.trim();
        let parsed = url::Url::parse(server)
            .context("Use an HTTPS server URL, e.g. https://vpn.example.com")?;
        if parsed.scheme() != "https" || parsed.host_str().is_none() {
            bail!("The VPN server must be an HTTPS URL");
        }
        if !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.fragment().is_some()
            || parsed.query().is_some()
        {
            bail!("Use a server URL without credentials, query parameters or fragments");
        }
        self.network.assignments()?;
        self.batch_mode.validate()?;
        if self.batch_mode.enabled && self.username.trim().is_empty() {
            bail!("Batch mode: enter the VPN username in this profile");
        }
        let mut args = vec![format!("--protocol={}", self.protocol)];
        for (flag, value) in [("user", &self.username), ("authgroup", &self.authgroup)] {
            if !value.is_empty() {
                if value.chars().any(char::is_control) {
                    bail!("{flag} contains control characters");
                }
                args.push(format!("--{flag}={value}"));
            }
        }
        for (flag, value) in [
            ("certificate", &self.certificate),
            ("sslkey", &self.private_key),
            ("cafile", &self.ca_file),
        ] {
            if !value.is_empty() {
                let path = Path::new(value);
                if !path.is_absolute() || !path.is_file() {
                    bail!("{flag}: select an existing file using an absolute path");
                }
                args.push(format!("--{flag}={value}"));
            }
        }
        if !self.private_key.is_empty() && self.certificate.is_empty() {
            bail!("A private key requires a client certificate");
        }
        if self.disable_dtls {
            args.push("--no-dtls".into());
        }
        args.push("--".into());
        args.push(server.into());
        Ok(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_preserve_untrusted_values_as_single_items() {
        let profile = Profile {
            server: "https://vpn.example.com/group".into(),
            username: "--config=/tmp/evil $(touch /tmp/nope)".into(),
            ..Profile::default()
        };
        assert_eq!(
            profile.args().unwrap(),
            vec![
                "--protocol=anyconnect",
                "--user=--config=/tmp/evil $(touch /tmp/nope)",
                "--",
                "https://vpn.example.com/group"
            ]
        );
    }

    #[test]
    fn rejects_credentials_and_non_https_servers() {
        for server in [
            "--config=evil",
            "http://vpn.example.com",
            "https://user:secret@vpn.example.com",
            "https://vpn.example.com/?token=secret",
            "https://vpn.example.com/#secret",
        ] {
            let profile = Profile {
                server: server.into(),
                ..Profile::default()
            };
            assert!(profile.args().is_err(), "{server}");
        }
    }
}
