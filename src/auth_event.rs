use serde::{Deserialize, Serialize};

pub const MAX_RECORD: usize = 128 * 1024;
pub const RECORD_PREFIX: &[u8] = b"auth:";

/// A worker request or its completion, scoped to the session nonce. Reply
/// contents never appear in these frames.
#[derive(Debug, Deserialize, Serialize)]
pub struct AuthEvent {
    pub sequence: u32,
    pub request: Option<Request>,
}

#[derive(Debug, Deserialize, Serialize)]
pub enum Request {
    Secret {
        label: String,
        context: Option<String>,
        kind: SecretKind,
    },
    Text {
        label: String,
        context: Option<String>,
    },
    Choice {
        label: String,
        context: Option<String>,
        choices: Vec<String>,
    },
    Certificate {
        host: String,
        port: i32,
        reason: String,
        fingerprint: String,
    },
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum SecretKind {
    Vpn,
    Additional,
    ClientCertificate,
}
