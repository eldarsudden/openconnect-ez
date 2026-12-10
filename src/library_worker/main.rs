//! A single-session frontend for the bundled libopenconnect.
//! The authorized helper owns this process and its private terminal.

mod auth;
#[path = "../auth_event.rs"]
mod auth_event;
mod ffi;

use anyhow::{Context, Result, bail, ensure};
use std::ffi::{CStr, CString, c_int};
use std::ptr::{NonNull, null};

struct Options {
    token: String,
    server: CString,
    protocol: CString,
    script: CString,
    ca: CString,
    certificate: Option<CString>,
    key: Option<CString>,
    username: Option<String>,
    group: Option<String>,
    dtls: bool,
    debug: bool,
    dpd: Option<i32>,
    mtu: Option<i32>,
    reconnect_timeout: i32,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self> {
        let [options @ .., end, server] = args else {
            bail!("Missing VPN connection arguments");
        };
        ensure!(end == "--", "Missing VPN server delimiter");
        let url = url::Url::parse(server).context("Invalid VPN server URL")?;
        ensure!(
            url.scheme() == "https"
                && url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "Invalid VPN server URL"
        );
        let mut options = options.iter().map(String::as_str);
        let mut protocol = None;
        let mut script = None;
        let mut token = None;
        let mut ca = None;
        let mut certificate = None;
        let mut key = None;
        let mut username = None;
        let mut group = None;
        let mut dtls = true;
        let mut debug = false;
        let mut dpd = None;
        let mut mtu = None;
        let mut reconnect_timeout = 300;
        for option in &mut options {
            let (flag, value) = option.split_once('=').unwrap_or((option, ""));
            match flag {
                "--protocol" if !value.is_empty() => protocol = Some(CString::new(value)?),
                "--no-dtls" if value.is_empty() => dtls = false,
                "--verbose" if value.is_empty() => debug = true,
                "--script" if !value.is_empty() => script = Some(CString::new(value)?),
                "--session-token"
                    if value.len() == 32 && value.bytes().all(|c| c.is_ascii_hexdigit()) =>
                {
                    token = Some(value.to_owned());
                }
                "--cafile" if !value.is_empty() => ca = Some(CString::new(value)?),
                "--certificate" => certificate = Some(CString::new(value)?),
                "--sslkey" => key = Some(CString::new(value)?),
                "--user" => username = Some(value.to_owned()),
                "--authgroup" => group = Some(value.to_owned()),
                "--force-dpd" => dpd = Some(number(value, 2..=3600)?),
                "--mtu" => mtu = Some(number(value, 576..=65535)?),
                "--reconnect-timeout" => reconnect_timeout = number(value, 0..=86400)?,
                _ => bail!("Unsupported VPN connection option"),
            }
        }
        Ok(Self {
            token: token.context("Missing VPN session token")?,
            server: CString::new(server.as_str())?,
            protocol: protocol.context("Missing VPN protocol")?,
            script: script.context("Missing bundled network script")?,
            ca: ca.context("Missing CA bundle")?,
            certificate,
            key,
            username,
            group,
            dtls,
            debug,
            dpd,
            mtu,
            reconnect_timeout,
        })
    }
}

fn number(value: &str, range: std::ops::RangeInclusive<i32>) -> Result<i32> {
    let value = value.parse()?;
    ensure!(range.contains(&value), "VPN numeric option is out of range");
    Ok(value)
}

fn check(result: c_int, operation: &str) -> Result<()> {
    ensure!(result == 0, "{operation} failed ({result})");
    Ok(())
}

struct Session(NonNull<ffi::Vpn>);

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: this process owns the session and its signal handling.
        unsafe {
            ffi::ez_finish_cancellation();
            ffi::openconnect_vpninfo_free(self.0.as_ptr());
        }
    }
}

fn connect(options: Options) -> Result<()> {
    let mut auth = auth::State::new(options.username, options.group, options.token);
    let context = std::ptr::from_mut(&mut auth);
    // SAFETY: the C library calls synchronously on this thread. The auth state
    // stays at the same address until after the session is freed.
    unsafe {
        check(ffi::openconnect_init_ssl(), "Initialize TLS")?;
        let session = Session(
            NonNull::new(ffi::ez_vpn_new(
                auth::certificate,
                auth::form,
                context.cast(),
            ))
            .context("Cannot allocate the VPN session")?,
        );
        let vpn = session.0.as_ptr();
        (*context).vpn = vpn;
        check(ffi::ez_setup_cancellation(vpn), "Set up cancellation")?;
        check(
            ffi::openconnect_set_protocol(vpn, options.protocol.as_ptr()),
            "Select VPN protocol",
        )?;
        ffi::openconnect_set_loglevel(vpn, if options.debug { 2 } else { 1 });
        ffi::openconnect_set_system_trust(vpn, 0);
        check(
            ffi::openconnect_set_cafile(vpn, options.ca.as_ptr()),
            "Set CA bundle",
        )?;
        if let Some(cert) = &options.certificate {
            check(
                ffi::openconnect_set_client_cert(
                    vpn,
                    cert.as_ptr(),
                    options.key.as_ref().map_or(null(), |key| key.as_ptr()),
                ),
                "Set client certificate",
            )?;
        }
        if let Some(dpd) = options.dpd {
            ffi::openconnect_set_dpd(vpn, dpd);
        }
        if let Some(mtu) = options.mtu {
            ffi::openconnect_set_reqmtu(vpn, mtu);
        }
        if !options.dtls {
            check(ffi::openconnect_disable_dtls(vpn), "Disable DTLS")?;
        }
        check(
            ffi::openconnect_parse_url(vpn, options.server.as_ptr()),
            "Parse VPN server",
        )?;
        let result = ffi::openconnect_obtain_cookie(vpn);
        if ffi::ez_cancelled() != 0 {
            return Ok(());
        }
        check(result, "Authenticate")?;
        let result = ffi::openconnect_make_cstp_connection(vpn);
        if ffi::ez_cancelled() != 0 {
            return Ok(());
        }
        check(result, "Open VPN connection")?;
        if options.dtls && ffi::openconnect_setup_dtls(vpn, 60) != 0 {
            ffi::openconnect_disable_dtls(vpn);
            eprintln!("Cannot set up UDP transport. Using TLS.");
        }
        if ffi::ez_cancelled() != 0 {
            return Ok(());
        }
        check(
            ffi::openconnect_setup_tun_device(vpn, options.script.as_ptr(), null()),
            "Set up tunnel device",
        )?;
        // Once the tunnel is up, let libopenconnect process cancellation and
        // run its disconnect hook even if an interrupt is already pending.
        let result = ffi::openconnect_mainloop(vpn, options.reconnect_timeout, 10);
        if ffi::ez_cancelled() != 0 {
            return Ok(());
        }
        check(result, "Run VPN connection")
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        // SAFETY: OpenConnect returns its static version string.
        let version = unsafe { CStr::from_ptr(ffi::openconnect_get_version()) };
        println!("libopenconnect {}", version.to_string_lossy());
        return Ok(());
    }
    connect(Options::parse(&args)?)
}
