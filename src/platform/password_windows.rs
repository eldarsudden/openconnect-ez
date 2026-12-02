//! Windows Credential Manager; passwords never fall back to profile files.
use anyhow::{Context, Result, ensure};
use windows_sys::Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*};
fn target(service: &str, id: &str) -> Vec<u16> {
    format!("{service}/{id}")
        .encode_utf16()
        .chain(Some(0))
        .collect()
}
pub fn set(service: &str, id: &str, bytes: &[u8]) -> Result<()> {
    ensure!(
        bytes.len() <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize,
        "VPN credential exceeds the Windows credential size limit"
    );
    let mut target = target(service, id);
    let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
    credential.Type = CRED_TYPE_GENERIC;
    credential.TargetName = target.as_mut_ptr();
    credential.CredentialBlobSize = bytes.len() as u32;
    credential.CredentialBlob = bytes.as_ptr().cast_mut();
    credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
    ensure!(
        unsafe { CredWriteW(&credential, 0) } != 0,
        "Cannot save VPN password: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}
pub fn get(service: &str, id: &str) -> Result<Vec<u8>> {
    let mut credential = std::ptr::null_mut();
    ensure!(
        unsafe {
            CredReadW(
                target(service, id).as_ptr(),
                CRED_TYPE_GENERIC,
                0,
                &mut credential,
            )
        } != 0,
        "Cannot read VPN password: {}",
        std::io::Error::last_os_error()
    );
    let bytes = unsafe {
        std::slice::from_raw_parts(
            (*credential).CredentialBlob,
            (*credential).CredentialBlobSize as usize,
        )
    }
    .to_vec();
    unsafe {
        CredFree(credential.cast());
    }
    Ok(bytes)
}
pub fn remove(service: &str, id: &str) -> Result<()> {
    if unsafe { CredDeleteW(target(service, id).as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_NOT_FOUND as i32) {
            return Err(error).context("Cannot delete VPN password");
        }
    }
    Ok(())
}
