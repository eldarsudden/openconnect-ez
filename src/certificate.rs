/// Matches the exact untrusted-certificate question emitted by the pinned
/// OpenConnect CLI, scoped to the hostname the user opted into trusting.
pub struct Approver {
    host: String,
    pending: Vec<u8>,
}

const PROMPT: &[u8] = b"Enter 'yes' to accept, 'no' to abort; anything else to view: ";

impl Approver {
    pub fn new(host: String) -> Self {
        Self {
            host,
            pending: Vec::new(),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> bool {
        self.pending.extend_from_slice(bytes);
        let mut approve = false;
        while let Some(start) = self.pending.windows(PROMPT.len()).position(|w| w == PROMPT) {
            let question: Vec<_> = self.pending.drain(..start + PROMPT.len()).collect();
            let header = format!(
                "Certificate from VPN server \"{}\" failed verification.",
                self.host
            );
            approve |= question
                .windows(header.len())
                .any(|w| w == header.as_bytes())
                && question
                    .windows(b"--servercert ".len())
                    .any(|w| w == b"--servercert ");
        }
        if self.pending.len() > 16384 {
            self.pending.drain(..self.pending.len() - 16384);
        }
        approve
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(host: &str) -> Vec<u8> {
        format!("Certificate from VPN server \"{host}\" failed verification.\nReason: unknown CA\n    --servercert pin-sha256:fixture\n{}", std::str::from_utf8(PROMPT).unwrap()).into_bytes()
    }

    #[test]
    fn matches_only_complete_questions_for_the_opted_in_host_once() {
        let mut detector = Approver::new("vpn.example.com".into());
        let mut count = 0;
        for byte in question("vpn.example.com") {
            count += usize::from(detector.push(&[byte]));
        }
        assert_eq!(count, 1);
        assert!(!detector.push(b""));
        assert!(!detector.push(&question("different.example.com")));
        assert!(!detector.push(PROMPT));
        assert!(!detector.push(b"Password: "));
    }

    #[test]
    fn certificate_trust_is_opt_in_for_old_and_new_profiles() {
        assert!(!crate::profile::Profile::default().always_trust_certificate);
        let profile: crate::profile::Profile =
            serde_json::from_str(r#"{"server":"https://vpn.example.com"}"#).unwrap();
        assert!(!profile.always_trust_certificate);
    }
}
