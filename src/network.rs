use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    pub automatic_routes: bool,
    pub routes: String,
    pub automatic_dns: bool,
    pub dns_servers: String,
    pub search_domains: String,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            automatic_routes: true,
            routes: String::new(),
            automatic_dns: true,
            dns_servers: String::new(),
            search_domains: String::new(),
        }
    }
}

fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter(|s| !s.is_empty())
}

impl Network {
    /// Validated assignments passed as individually shell-quoted wrapper arguments.
    /// The same snapshot is used for connect, reconnect and disconnect cleanup.
    pub fn assignments(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        if !self.automatic_routes {
            let (mut v4, mut v6) = (0, 0);
            for route in entries(&self.routes) {
                let (address, prefix) = route
                    .split_once('/')
                    .context("Routes must use CIDR, e.g. 10.0.0.0/8")?;
                let ip: IpAddr = address.parse().context("Invalid route IP address")?;
                let prefix: u32 = prefix.parse().context("Invalid route prefix")?;
                match ip {
                    IpAddr::V4(ip) => {
                        if prefix > 32 {
                            bail!("IPv4 prefix must be between 0 and 32");
                        }
                        let mask = if prefix == 0 {
                            0
                        } else {
                            u32::MAX << (32 - prefix)
                        };
                        let network = u32::from(ip) & mask;
                        // The unchanged upstream script treats 0.0.0.0 as a default route.
                        if network == 0 && prefix != 0 {
                            bail!("A route starting at 0.0.0.0 must use /0");
                        }
                        out.extend([
                            format!("CISCO_SPLIT_INC_{v4}_ADDR={}", Ipv4Addr::from(network)),
                            format!("CISCO_SPLIT_INC_{v4}_MASK={}", Ipv4Addr::from(mask)),
                            format!("CISCO_SPLIT_INC_{v4}_MASKLEN={prefix}"),
                        ]);
                        v4 += 1;
                    }
                    IpAddr::V6(ip) => {
                        if prefix > 128 {
                            bail!("IPv6 prefix must be between 0 and 128");
                        }
                        let mask = if prefix == 0 {
                            0
                        } else {
                            u128::MAX << (128 - prefix)
                        };
                        out.extend([
                            format!(
                                "CISCO_IPV6_SPLIT_INC_{v6}_ADDR={}",
                                Ipv6Addr::from(u128::from(ip) & mask)
                            ),
                            format!("CISCO_IPV6_SPLIT_INC_{v6}_MASKLEN={prefix}"),
                        ]);
                        v6 += 1;
                    }
                }
                if v4 + v6 > 256 {
                    bail!("At most 256 manual routes are supported");
                }
            }
            // Nonempty zero counts suppress the upstream default-route fallback.
            out.extend([
                format!("CISCO_SPLIT_INC={v4}"),
                format!("CISCO_IPV6_SPLIT_INC={v6}"),
                "CISCO_SPLIT_EXC=0".into(),
                "CISCO_IPV6_SPLIT_EXC=0".into(),
            ]);
        }
        if !self.automatic_dns {
            let servers = entries(&self.dns_servers)
                .map(|s| {
                    s.parse::<IpAddr>()
                        .context("DNS servers must be IP addresses")
                })
                .collect::<Result<Vec<_>>>()?;
            if servers.len() > 16 {
                bail!("At most 16 DNS servers are supported");
            }
            let domains: Vec<_> = entries(&self.search_domains).collect();
            if domains.len() > 16
                || domains.iter().any(|d| {
                    d.len() > 253
                        || d.split('.').any(|label| {
                            label.is_empty()
                                || label.len() > 63
                                || label.starts_with('-')
                                || label.ends_with('-')
                                || !label
                                    .bytes()
                                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                        })
                })
            {
                bail!("Use DNS search domains such as corp.example.com");
            }
            // On Darwin vpnc-script passes this list to scutil/networksetup, which
            // accept both IP families. Its DNS setup is gated on INTERNAL_IP4_DNS.
            out.extend([
                format!(
                    "INTERNAL_IP4_DNS={}",
                    servers
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
                "INTERNAL_IP6_DNS=".into(),
                format!("CISCO_DEF_DOMAIN={}", domains.join(" ")),
                "CISCO_SPLIT_DNS=".into(),
            ]);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_defaults_and_disabled_server_configuration() {
        assert!(
            serde_json::from_str::<Network>("{}")
                .unwrap()
                .assignments()
                .unwrap()
                .is_empty()
        );
        let n = Network {
            automatic_routes: false,
            automatic_dns: false,
            ..Network::default()
        };
        let args = n.assignments().unwrap();
        assert!(args.contains(&"CISCO_SPLIT_INC=0".into()));
        assert!(args.contains(&"CISCO_IPV6_SPLIT_INC=0".into()));
        assert!(args.contains(&"INTERNAL_IP4_DNS=".into()));
    }

    #[cfg(unix)]
    #[test]
    fn wrapper_overrides_server_values_on_every_hook_without_network_changes() {
        let n = Network {
            automatic_routes: false,
            routes: "10.20.0.0/16 2001:db8::/32".into(),
            automatic_dns: false,
            dns_servers: "10.20.0.53,2001:db8::53".into(),
            search_domains: "corp.example.com".into(),
        };
        let restored: Network = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        for reason in ["connect", "reconnect", "disconnect"] {
            let output = std::process::Command::new("/bin/sh")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/packaging/vpnc-status.sh"
                ))
                .args(["/usr/bin/env", "fixture"])
                .args(restored.assignments().unwrap())
                .env("reason", reason)
                .env("CISCO_SPLIT_INC", "99")
                .env("CISCO_SPLIT_EXC", "10")
                .env("CISCO_IPV6_SPLIT_INC", "99")
                .env("INTERNAL_IP4_DNS", "192.0.2.53")
                .env("INTERNAL_IP6_DNS", "2001:db8:ffff::53")
                .env("CISCO_DEF_DOMAIN", "server.example")
                .output()
                .unwrap();
            assert!(output.status.success());
            let env = String::from_utf8(output.stdout).unwrap();
            for expected in [
                "CISCO_SPLIT_INC=1",
                "CISCO_IPV6_SPLIT_INC=1",
                "CISCO_SPLIT_EXC=0",
                "CISCO_SPLIT_INC_0_MASK=255.255.0.0",
                "INTERNAL_IP4_DNS=10.20.0.53 2001:db8::53",
                "INTERNAL_IP6_DNS=",
                "CISCO_DEF_DOMAIN=corp.example.com",
            ] {
                assert!(
                    env.lines().any(|line| line == expected),
                    "{reason}: {expected}"
                );
            }
        }
        // Independent modes: disabling DNS does not override server routes.
        let dns_only = Network {
            automatic_dns: false,
            ..Network::default()
        }
        .assignments()
        .unwrap();
        assert!(!dns_only.iter().any(|a| a.starts_with("CISCO_SPLIT_INC")));
        let routes_only = Network {
            automatic_routes: false,
            ..Network::default()
        }
        .assignments()
        .unwrap();
        assert!(!routes_only.iter().any(|a| a.starts_with("INTERNAL_IP")));
    }

    #[test]
    fn canonicalizes_routes_and_rejects_invalid_or_executable_input() {
        let mut n = Network {
            automatic_routes: false,
            routes: "10.20.3.4/16,2001:db8::1/32 0.0.0.0/0 ::/0".into(),
            automatic_dns: false,
            dns_servers: "10.20.0.53,2001:db8::53".into(),
            search_domains: "corp.example.com".into(),
        };
        let args = n.assignments().unwrap();
        assert!(args.contains(&"CISCO_SPLIT_INC_0_ADDR=10.20.0.0".into()));
        assert!(args.contains(&"CISCO_IPV6_SPLIT_INC_0_ADDR=2001:db8::".into()));
        for route in ["1.2.3.4/33", "::1/129", "1.2.3.4", "$(id)/8", "0.0.0.0/8"] {
            n.routes = route.into();
            assert!(n.assignments().is_err());
        }
        n.routes.clear();
        n.dns_servers = "$(id)".into();
        assert!(n.assignments().is_err());
        n.dns_servers.clear();
        n.search_domains = "corp.example;$(id)".into();
        assert!(n.assignments().is_err());
    }
}
