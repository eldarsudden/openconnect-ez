use crate::auth_event::{AuthEvent, MAX_RECORD, RECORD_PREFIX};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    Stopping,
    Failed,
}

impl ConnectionState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::Connecting => "Connecting / signing in",
            Self::Connected => "Connected",
            Self::Reconnecting => "Reconnecting",
            Self::Stopping => "Disconnecting",
            Self::Failed => "Connection failed",
        }
    }
}

pub enum Decoded {
    Text(Vec<u8>),
    State(ConnectionState),
    Auth(AuthEvent),
}

pub struct Decoder {
    prefix: Vec<u8>,
    pending: Vec<u8>,
}

impl Decoder {
    pub fn new(token: &str) -> Self {
        Self {
            prefix: format!("\x1eOC_EZ_{token}:").into_bytes(),
            pending: Vec::new(),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<Decoded> {
        self.pending.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            if let Some(position) = self
                .pending
                .windows(self.prefix.len())
                .position(|w| w == self.prefix)
            {
                if position > 0 {
                    out.push(Decoded::Text(self.pending.drain(..position).collect()));
                }
                if let Some(end) = self.pending[self.prefix.len()..]
                    .iter()
                    .position(|b| *b == 0x1f)
                {
                    let end = self.prefix.len() + end;
                    let body = &self.pending[self.prefix.len()..end];
                    let state = match body {
                        b"connected" => Some(ConnectionState::Connected),
                        b"reconnecting" => Some(ConnectionState::Reconnecting),
                        b"stopping" => Some(ConnectionState::Stopping),
                        b"disconnected" => Some(ConnectionState::Disconnected),
                        b"failed" => Some(ConnectionState::Failed),
                        _ => None,
                    };
                    let auth = if body.len() <= MAX_RECORD {
                        body.strip_prefix(RECORD_PREFIX)
                            .and_then(|json| serde_json::from_slice::<AuthEvent>(json).ok())
                    } else {
                        None
                    };
                    let frame: Vec<_> = self.pending.drain(..=end).collect();
                    if let Some(state) = state {
                        out.push(Decoded::State(state));
                    } else if let Some(auth) = auth {
                        out.push(Decoded::Auth(auth));
                    } else {
                        out.push(Decoded::Text(frame));
                    }
                    continue;
                }
                if self.pending.len() <= self.prefix.len() + MAX_RECORD {
                    break;
                }
                out.push(Decoded::Text(self.pending.drain(..1).collect()));
            } else {
                let keep = (1..self.prefix.len())
                    .rev()
                    .find(|&n| self.pending.ends_with(&self.prefix[..n]))
                    .unwrap_or(0);
                let take = self.pending.len() - keep;
                if take > 0 {
                    out.push(Decoded::Text(self.pending.drain(..take).collect()));
                }
                break;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_own_session_frames_change_connection_state_even_when_split_into_bytes() {
        let mut decoder = Decoder::new("nonce");
        let mut states = Vec::new();
        let mut text = Vec::new();
        for byte in "Привет\n\x1eOC_EZ_wrong:connected\x1f\n\x1eOC_EZ_nonce:connected\x1f\n\x1eOC_EZ_nonce:reconnecting\x1f\n\x1eOC_EZ_nonce:disconnected\x1f\n".as_bytes() {
            for event in decoder.push(&[*byte]) {
                match event {
                    Decoded::State(state) => states.push(state),
                    Decoded::Text(bytes) => text.extend(bytes),
                    Decoded::Auth(_) => panic!("Unexpected authentication event"),
                }
            }
        }
        assert_eq!(
            states,
            [
                ConnectionState::Connected,
                ConnectionState::Reconnecting,
                ConnectionState::Disconnected
            ]
        );
        assert!(String::from_utf8(text).unwrap().contains("Привет"));
    }

    #[test]
    fn structured_authentication_frames_are_nonce_scoped_and_hidden_from_output() {
        let payload =
            br#"auth:{"sequence":3,"request":{"Secret":{"label":"Password:","context":"Login error.","kind":"Vpn"}}}"#;
        let mut decoder = Decoder::new("session");
        let mut events = Vec::new();
        let bytes = [
            b"\x1eOC_EZ_other:".as_slice(),
            payload,
            b"\x1f\r\n\x1eOC_EZ_session:",
            payload,
            b"\x1f",
        ]
        .concat();
        for byte in bytes {
            events.extend(decoder.push(&[byte]));
        }
        let records = events
            .iter()
            .filter_map(|event| match event {
                Decoded::Auth(record) => Some(record),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [
            AuthEvent {
                sequence,
                request:
                    Some(crate::auth_event::Request::Secret {
                        label,
                        context,
                        kind: crate::auth_event::SecretKind::Vpn,
                    }),
            },
        ] = records.as_slice()
        else {
            panic!("Expected one secret prompt from the current session");
        };
        assert_eq!(
            (*sequence, label.as_str(), context.as_deref()),
            (3, "Password:", Some("Login error."))
        );
        assert!(matches!(events.last(), Some(Decoded::Auth(_))));
    }

    #[test]
    fn cyrillic_survives_fragmented_pty_reads_and_terminal_escape_codes() {
        let mut parser = vt100::Parser::new(24, 80, 0);
        for byte in "\x1b[32mПодключено: пользователь\x1b[0m\r\n".as_bytes() {
            parser.process(&[*byte]);
        }
        assert!(
            parser
                .screen()
                .contents()
                .contains("Подключено: пользователь")
        );
    }

    #[cfg(unix)]
    #[test]
    fn network_script_events_follow_success_failure_and_reconnect_without_a_real_vpn() {
        for (reason, script, expected) in [
            ("connect", "/usr/bin/true", vec![ConnectionState::Connected]),
            (
                "attempt-reconnect",
                "/usr/bin/true",
                vec![ConnectionState::Reconnecting],
            ),
            (
                "reconnect",
                "/usr/bin/true",
                vec![ConnectionState::Connected],
            ),
            (
                "disconnect",
                "/usr/bin/true",
                vec![ConnectionState::Stopping, ConnectionState::Disconnected],
            ),
            ("connect", "/usr/bin/false", vec![ConnectionState::Failed]),
        ] {
            let output = std::process::Command::new("/bin/sh")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/packaging/vpnc-status.sh"
                ))
                .args([script, "fixture"])
                .env("reason", reason)
                .output()
                .unwrap();
            let states: Vec<_> = Decoder::new("fixture")
                .push(&output.stderr)
                .into_iter()
                .filter_map(|event| match event {
                    Decoded::State(state) => Some(state),
                    _ => None,
                })
                .collect();
            assert_eq!(states, expected);
            assert_eq!(output.status.success(), script.ends_with("true"));
        }
    }
}
