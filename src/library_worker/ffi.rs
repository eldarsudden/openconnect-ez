//! Public OpenConnect C API from the release pinned in the engine lock.

use std::ffi::{c_char, c_int, c_uint, c_void};

#[repr(C)]
pub struct Vpn {
    _opaque: [u8; 0],
}

pub const FORM_TEXT: c_int = 1;
pub const FORM_PASSWORD: c_int = 2;
pub const FORM_SELECT: c_int = 3;
pub const FORM_HIDDEN: c_int = 4;
pub const FORM_TOKEN: c_int = 5;
pub const FORM_IGNORE: c_uint = 1;
pub const FORM_SECOND_AUTH: c_uint = 0x8000;
pub const FORM_OK: c_int = 0;
pub const FORM_CANCELLED: c_int = 1;
pub const FORM_NEW_GROUP: c_int = 2;

#[repr(C)]
pub struct Field {
    pub next: *mut Field,
    pub kind: c_int,
    pub name: *const c_char,
    pub label: *const c_char,
    pub value: *const c_char,
    pub flags: c_uint,
    pub reserved: *mut c_void,
}

#[repr(C)]
pub struct Choice {
    pub name: *const c_char,
    pub label: *const c_char,
    pub auth_type: *const c_char,
    pub override_name: *const c_char,
    pub override_label: *const c_char,
}

#[repr(C)]
pub struct Select {
    pub field: Field,
    pub count: c_int,
    pub choices: *const *const Choice,
}

#[repr(C)]
pub struct Form {
    pub banner: *const c_char,
    pub message: *const c_char,
    pub error: *const c_char,
    pub id: *const c_char,
    pub method: *const c_char,
    pub action: *const c_char,
    pub fields: *mut Field,
    pub group: *mut Select,
    pub group_selection: c_int,
}

pub type CertificateCallback = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
pub type AuthCallback = unsafe extern "C" fn(*mut c_void, *mut Form) -> c_int;

unsafe extern "C" {
    pub fn ez_vpn_new(
        certificate: CertificateCallback,
        form: AuthCallback,
        context: *mut c_void,
    ) -> *mut Vpn;
    pub fn ez_setup_cancellation(vpn: *mut Vpn) -> c_int;
    pub fn ez_finish_cancellation();
    pub fn ez_cancelled() -> c_int;
    pub fn ez_terminal_reply(
        prompt: *const c_char,
        frame: *const u8,
        frame_len: usize,
        reply: *mut c_char,
        capacity: c_int,
    ) -> c_int;

    pub fn openconnect_init_ssl() -> c_int;
    pub fn openconnect_get_version() -> *const c_char;
    pub fn openconnect_vpninfo_free(vpn: *mut Vpn);
    pub fn openconnect_parse_url(vpn: *mut Vpn, url: *const c_char) -> c_int;
    pub fn openconnect_set_protocol(vpn: *mut Vpn, protocol: *const c_char) -> c_int;
    pub fn openconnect_set_loglevel(vpn: *mut Vpn, level: c_int);
    pub fn openconnect_set_system_trust(vpn: *mut Vpn, enabled: c_uint);
    pub fn openconnect_set_cafile(vpn: *mut Vpn, path: *const c_char) -> c_int;
    pub fn openconnect_set_client_cert(
        vpn: *mut Vpn,
        certificate: *const c_char,
        key: *const c_char,
    ) -> c_int;
    pub fn openconnect_set_dpd(vpn: *mut Vpn, seconds: c_int);
    pub fn openconnect_set_reqmtu(vpn: *mut Vpn, mtu: c_int);
    pub fn openconnect_disable_dtls(vpn: *mut Vpn) -> c_int;
    pub fn openconnect_get_dnsname(vpn: *mut Vpn) -> *const c_char;
    pub fn openconnect_get_port(vpn: *mut Vpn) -> c_int;
    pub fn openconnect_get_peer_cert_hash(vpn: *mut Vpn) -> *const c_char;
    pub fn openconnect_set_option_value(field: *mut Field, value: *const c_char) -> c_int;
    pub fn openconnect_obtain_cookie(vpn: *mut Vpn) -> c_int;
    pub fn openconnect_make_cstp_connection(vpn: *mut Vpn) -> c_int;
    pub fn openconnect_setup_dtls(vpn: *mut Vpn, period: c_int) -> c_int;
    pub fn openconnect_setup_tun_device(
        vpn: *mut Vpn,
        script: *const c_char,
        iface: *const c_char,
    ) -> c_int;
    pub fn openconnect_mainloop(vpn: *mut Vpn, timeout: c_int, reconnect_interval: c_int) -> c_int;
}
