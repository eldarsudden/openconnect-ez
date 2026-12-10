use anyhow::{Context, Result, bail};
use serde::Deserialize;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Release {
    version: String,
}

#[derive(Deserialize)]
struct ReleaseLock {
    openconnect: Release,
}

pub fn version() -> String {
    let lock: ReleaseLock = serde_json::from_str(include_str!("../packaging/engine.lock.json"))
        .expect("the bundled release lock must be valid");
    lock.openconnect.version
}

const WORKER: &str = if cfg!(windows) {
    "openconnect-ez-library-worker.exe"
} else {
    "openconnect-ez-library-worker"
};

pub struct Engine {
    pub binary: PathBuf,
    script: PathBuf,
    status_script: PathBuf,
    ca_bundle: PathBuf,
}

impl Engine {
    pub fn locate() -> Result<Self> {
        let exe = std::env::current_exe().context("Cannot locate the app bundle")?;
        #[cfg(target_os = "macos")]
        let contents = exe
            .parent()
            .and_then(Path::parent)
            .context("Cannot locate app resources")?;
        #[cfg(target_os = "macos")]
        if exe
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name == "MacOS")
        {
            return Self::from_contents(contents);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let directory = exe.parent().context("Missing application directory")?;
            let runtime = directory.join("engine");
            if runtime.join("bin").join(WORKER).is_file() {
                return Self::from_runtime(&runtime);
            }
        }
        #[cfg(debug_assertions)]
        {
            let platform = match std::env::consts::OS {
                "macos" if cfg!(target_arch = "aarch64") => "arm64".into(),
                "linux" => format!("linux-{}", std::env::consts::ARCH),
                "windows" => "windows-x86_64".into(),
                _ => std::env::consts::ARCH.into(),
            };
            let runtime = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target/engine")
                .join(platform)
                .join("runtime");
            Self::from_paths(exe.with_file_name(WORKER), runtime.join("share"))
        }
        #[cfg(not(debug_assertions))]
        bail!(
            "The bundled VPN engine is missing. Run OpenConnect EZ from its complete installation."
        )
    }

    #[cfg(any(target_os = "macos", all(test, unix)))]
    pub(crate) fn from_contents(contents: &Path) -> Result<Self> {
        Self::from_paths(
            contents.join("Helpers").join(WORKER),
            contents.join("Resources/OpenConnect"),
        )
    }

    #[cfg(not(target_os = "macos"))]
    pub(crate) fn from_runtime(runtime: &Path) -> Result<Self> {
        Self::from_paths(runtime.join("bin").join(WORKER), runtime.join("share"))
    }

    fn from_paths(binary: PathBuf, share: PathBuf) -> Result<Self> {
        let engine = Self {
            binary,
            script: share.join(if cfg!(windows) {
                "vpnc-script-win.js"
            } else {
                "vpnc-script"
            }),
            status_script: share.join(if cfg!(windows) {
                "vpnc-status.js"
            } else {
                "vpnc-status.sh"
            }),
            ca_bundle: share.join("ca-bundle.pem"),
        };
        for path in [&engine.binary, &engine.script, &engine.status_script] {
            #[cfg(unix)]
            let executable = path
                .metadata()
                .is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
            #[cfg(windows)]
            let executable = true;
            if !path.is_file() || !executable {
                bail!(
                    "Bundled VPN component is missing or not executable: {}. Rebuild or reinstall the complete app.",
                    path.display()
                );
            }
        }
        if !engine.ca_bundle.is_file() {
            bail!("The bundled CA certificate file is missing");
        }
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(share.join("manifest.json"))?)?;
        if manifest["openconnect"].as_str() != Some(version().as_str()) {
            bail!(
                "The bundled OpenConnect release does not match this GUI. Rebuild or reinstall the complete app."
            );
        }
        Ok(engine)
    }

    pub fn worker_args(&self, mut args: Vec<String>, token: &str) -> Result<Vec<String>> {
        let position = args
            .iter()
            .position(|arg| arg == "--")
            .context("Missing VPN server argument")?;
        // On Unix libopenconnect passes the network script to a shell. Quote
        // each argument independently, including the trusted resource paths.
        #[cfg(unix)]
        let script = self
            .script
            .to_str()
            .context("The app path must be valid UTF-8")?;
        #[cfg(unix)]
        let mut bundled = vec![
            format!(
                "--script={} {} {}",
                shell_quote(
                    self.status_script
                        .to_str()
                        .context("The app path must be valid UTF-8")?
                ),
                shell_quote(script),
                shell_quote(token)
            ),
            format!("--session-token={token}"),
        ];
        #[cfg(windows)]
        let mut bundled = {
            // OpenConnect invokes CScript itself and quotes the entire path.
            // Per-session data is passed via the helper's private environment.
            vec![
                format!("--script={}", self.status_script.display()),
                format!("--session-token={token}"),
            ]
        };
        if !args[..position]
            .iter()
            .any(|arg| arg.starts_with("--cafile="))
        {
            bundled.push(format!(
                "--cafile={}",
                self.ca_bundle
                    .to_str()
                    .context("The app path must be valid UTF-8")?
            ));
        }
        args.splice(position..position, bundled);
        Ok(args)
    }
}

#[cfg(unix)]
pub(crate) fn shell_quote(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn incomplete_or_wrong_release_bundle_is_rejected() {
        let dir = std::env::temp_dir().join(format!("oc-ez-engine-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let binary = dir.join(WORKER);
        assert!(Engine::from_paths(binary.clone(), dir.clone()).is_err());
        for path in [
            &binary,
            &dir.join("vpnc-script"),
            &dir.join("vpnc-status.sh"),
        ] {
            std::fs::write(path, "fixture").unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(Engine::from_paths(binary.clone(), dir.clone()).is_err());
        std::fs::write(dir.join("ca-bundle.pem"), "fixture").unwrap();
        std::fs::write(dir.join("manifest.json"), r#"{"openconnect":"0.0"}"#).unwrap();
        assert!(Engine::from_paths(binary.clone(), dir.clone()).is_err());
        std::fs::write(
            dir.join("manifest.json"),
            format!(r#"{{"openconnect":"{}"}}"#, version()),
        )
        .unwrap();
        assert!(Engine::from_paths(binary, dir.clone()).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bundled_paths_support_spaces_apostrophes_and_shell_characters() {
        let share = PathBuf::from(
            "/Applications/Alice's $(echo VPN) EZ.app/Contents/Resources/OpenConnect",
        );
        let engine = Engine {
            binary: PathBuf::from("/unused"),
            script: share.join(if cfg!(windows) {
                "vpnc-script-win.js"
            } else {
                "vpnc-script"
            }),
            status_script: share.join(if cfg!(windows) {
                "vpnc-status.js"
            } else {
                "vpnc-status.sh"
            }),
            ca_bundle: share.join("ca-bundle.pem"),
        };
        let args = engine
            .worker_args(
                vec![
                    "--protocol=anyconnect".into(),
                    "--".into(),
                    "https://vpn.example.com".into(),
                ],
                "nonce",
            )
            .unwrap();
        assert_eq!(args[args.len() - 2], "--");
        let script = args
            .iter()
            .find_map(|arg| arg.strip_prefix("--script="))
            .unwrap();
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &format!("set -- {script}; printf '%s\\n' \"$@\"")])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!(
                "{}\n{}\nnonce\n",
                engine.status_script.display(),
                engine.script.display()
            )
        );
        assert!(args.contains(&"--session-token=nonce".into()));
    }

    #[test]
    fn explicit_ca_is_preserved_instead_of_the_bundled_default() {
        let engine = Engine {
            binary: "/bin/openconnect-ez-library-worker".into(),
            script: "/app/vpnc-script".into(),
            status_script: "/app/vpnc-status.sh".into(),
            ca_bundle: "/app/ca.pem".into(),
        };
        let args = engine
            .worker_args(
                vec![
                    "--cafile=/work/private CA.pem".into(),
                    "--".into(),
                    "https://vpn.example.com".into(),
                ],
                "nonce",
            )
            .unwrap();
        assert_eq!(
            args.iter()
                .filter(|arg| arg.starts_with("--cafile="))
                .count(),
            1
        );
        assert!(args.contains(&"--cafile=/work/private CA.pem".into()));
    }
}
