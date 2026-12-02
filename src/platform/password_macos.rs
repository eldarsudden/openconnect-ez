use anyhow::{Context, Result};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
pub fn remove(service: &str, id: &str) -> Result<()> {
    match delete_generic_password(service, id) {
        Ok(()) => Ok(()),
        Err(error) if error.code() == -25300 => Ok(()),
        Err(error) => Err(error).context("Cannot remove the VPN password from Keychain"),
    }
}
pub fn get(service: &str, id: &str) -> Result<Vec<u8>> {
    Ok(get_generic_password(service, id)?)
}
pub fn set(service: &str, id: &str, bytes: &[u8]) -> Result<()> {
    Ok(set_generic_password(service, id, bytes)?)
}
