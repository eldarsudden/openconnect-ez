#[cfg(unix)]
#[path = "platform/session_unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "platform/session_windows.rs"]
mod platform;
use crate::{
    auth_event::{AuthEvent, Request},
    connection::{ConnectionState, Decoded},
};
pub use platform::*;

pub enum Output {
    Bytes(Vec<u8>),
    Error(String),
    State(ConnectionState),
    Auth {
        event: AuthEvent,
        auto_approve: bool,
    },
}

impl Output {
    fn from_decoded(event: Decoded, trust_host: Option<&str>) -> Self {
        match event {
            Decoded::Text(bytes) => Self::Bytes(bytes),
            Decoded::State(state) => Self::State(state),
            Decoded::Auth(event) => {
                let auto_approve = matches!(
                    &event.request,
                    Some(Request::Certificate { host, .. }) if trust_host == Some(host.as_str())
                );
                Self::Auth {
                    event,
                    auto_approve,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_approves_only_a_certificate_callback_for_the_configured_host() {
        let trusted = Some("vpn.example.com");
        let certificate = |host: &str| {
            Decoded::Auth(AuthEvent {
                sequence: 1,
                request: Some(Request::Certificate {
                    host: host.into(),
                    port: 443,
                    reason: "Unknown CA".into(),
                    fingerprint: "fixture".into(),
                }),
            })
        };
        assert!(matches!(
            Output::from_decoded(certificate("vpn.example.com"), trusted),
            Output::Auth {
                auto_approve: true,
                ..
            }
        ));
        assert!(matches!(
            Output::from_decoded(certificate("other.example.com"), trusted),
            Output::Auth {
                auto_approve: false,
                ..
            }
        ));
        assert!(matches!(
            Output::from_decoded(certificate("vpn.example.com"), None),
            Output::Auth {
                auto_approve: false,
                ..
            }
        ));
        assert!(matches!(
            Output::from_decoded(Decoded::Text(b"Enter 'yes' to accept".to_vec()), trusted),
            Output::Bytes(_)
        ));
    }
}
