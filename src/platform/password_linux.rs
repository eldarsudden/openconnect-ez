//! libsecret's CLI talks to the logged-in user's Secret Service. No disk fallback.
use anyhow::{Context, Result, ensure};
use std::{
    io::Write,
    process::{Command, Stdio},
};
fn command(action: &str, service: &str, id: &str) -> Command {
    let mut command = Command::new("/usr/bin/secret-tool");
    command.arg(action);
    if action == "search" {
        command.arg("--unlock");
    }
    if action == "store" {
        command.arg("--label=OpenConnect EZ VPN password");
    }
    command.args(["service", service, "profile", id]);
    command
}
pub fn get(service: &str, id: &str) -> Result<Vec<u8>> {
    let output = command("lookup", service, id)
        .output()
        .context("Cannot open Secret Service; install libsecret-tools and unlock your keyring")?;
    ensure!(
        output.status.success(),
        "Cannot read the VPN password from Secret Service"
    );
    let mut bytes = output.stdout;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    Ok(bytes)
}
pub fn set(service: &str, id: &str, bytes: &[u8]) -> Result<()> {
    let mut child = command("store", service, id)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("Cannot open Secret Service")?;
    child
        .stdin
        .take()
        .context("Missing secret input")?
        .write_all(bytes)?;
    ensure!(
        child.wait()?.success(),
        "Cannot save the VPN password; unlock your Secret Service keyring"
    );
    Ok(())
}
pub fn remove(service: &str, id: &str) -> Result<()> {
    // secret-tool returns 1 for an absent item as well as a backend error.
    // Query first so backend failures never masquerade as successful deletion.
    let mut output = command("search", service, id).output()?;
    use zeroize::Zeroize;
    output.stdout.zeroize();
    if output.status.code() == Some(1) && output.stderr.is_empty() {
        return Ok(());
    }
    ensure!(output.status.success(), "Cannot query Secret Service");
    ensure!(
        command("clear", service, id).status()?.success(),
        "Cannot delete the saved VPN password"
    );
    Ok(())
}
