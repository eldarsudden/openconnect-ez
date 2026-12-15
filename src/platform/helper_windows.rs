//! Temporary UAC broker. Validated profiles only; no arbitrary command RPC.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::{
        Console::*, Pipes::*, SystemInformation::GetWindowsDirectoryW,
        SystemServices::MAXIMUM_ALLOWED, Threading::*,
    },
    UI::{Shell::*, WindowsAndMessaging::*},
};
use zeroize::{Zeroize, Zeroizing};
const MAX_FRAME: usize = 256 * 1024;
fn wide(value: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.as_ref().encode_wide().chain(Some(0)).collect()
}
fn write_json(file: &mut File, value: &impl Serialize) -> Result<()> {
    let bytes = Zeroizing::new(serde_json::to_vec(value)?);
    ensure!(bytes.len() <= MAX_FRAME, "Helper message is too large");
    file.write_all(&(bytes.len() as u32).to_be_bytes())?;
    file.write_all(&bytes)?;
    Ok(())
}
fn read_json<T: DeserializeOwned>(file: &mut File) -> Result<T> {
    let mut size = [0; 4];
    file.read_exact(&mut size)?;
    let size = u32::from_be_bytes(size) as usize;
    ensure!(size <= MAX_FRAME, "Helper message is too large");
    let mut bytes = Zeroizing::new(vec![0; size]);
    file.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}
#[derive(Serialize, Deserialize)]
enum Request {
    Start {
        profile: Box<crate::profile::Profile>,
        token: String,
    },
    Echo,
    Send {
        text: String,
        secret: bool,
    },
    Interrupt,
    Poll,
}
impl Drop for Request {
    fn drop(&mut self) {
        if let Self::Send { text, .. } = self {
            text.zeroize();
        }
    }
}
#[derive(Default, Serialize, Deserialize)]
pub struct Response {
    error: Option<String>,
    pub echo: bool,
    pub exit: Option<u32>,
    pub output: Vec<u8>,
}
fn rpc(pipe: &Mutex<File>, request: &Request) -> Result<Response> {
    let mut pipe = pipe
        .lock()
        .map_err(|_| anyhow::anyhow!("Helper connection failed"))?;
    write_json(&mut pipe, request)?;
    let response: Response = read_json(&mut pipe)?;
    if let Some(error) = &response.error {
        bail!("{error}");
    }
    Ok(response)
}
fn peer(file: &File, server: bool) -> Result<u32> {
    let mut pid = 0;
    let ok = unsafe {
        if server {
            GetNamedPipeServerProcessId(file.as_raw_handle(), &mut pid)
        } else {
            GetNamedPipeClientProcessId(file.as_raw_handle(), &mut pid)
        }
    };
    ensure!(ok != 0, "Cannot identify helper pipe peer");
    Ok(pid)
}
fn user_sid() -> Result<String> {
    let mut token = std::ptr::null_mut();
    ensure!(
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } != 0,
        "Cannot identify current user"
    );
    let token = unsafe { File::from_raw_handle(token) };
    let mut size = 0;
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            std::ptr::null_mut(),
            0,
            &mut size,
        );
    }
    let mut storage = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
    ensure!(
        unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                storage.as_mut_ptr().cast(),
                size,
                &mut size,
            )
        } != 0,
        "Cannot read user identity"
    );
    let user = unsafe { &*storage.as_ptr().cast::<TOKEN_USER>() };
    let mut value = std::ptr::null_mut();
    ensure!(
        unsafe { ConvertSidToStringSidW(user.User.Sid, &mut value) } != 0,
        "Cannot format user identity"
    );
    let mut len = 0;
    unsafe {
        while *value.add(len) != 0 {
            len += 1;
        }
    }
    let sid = String::from_utf16(unsafe { std::slice::from_raw_parts(value, len) });
    unsafe {
        LocalFree(value.cast());
    }
    Ok(sid?)
}
fn descriptor(sddl: &str) -> Result<PSECURITY_DESCRIPTOR> {
    let mut security = std::ptr::null_mut();
    ensure!(
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(sddl).as_ptr(),
                SDDL_REVISION_1,
                &mut security,
                std::ptr::null_mut(),
            )
        } != 0,
        "Cannot protect helper resources"
    );
    Ok(security)
}
fn pipe(name: &str) -> Result<File> {
    let security = descriptor(&format!(
        "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{})",
        user_sid()?
    ))?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security,
        bInheritHandle: 0,
    };
    let handle = unsafe {
        CreateNamedPipeW(
            wide(name).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            MAX_FRAME as u32,
            MAX_FRAME as u32,
            5000,
            &attributes,
        )
    };
    unsafe {
        LocalFree(security);
    }
    ensure!(
        handle != INVALID_HANDLE_VALUE,
        "Cannot create helper pipe: {}",
        std::io::Error::last_os_error()
    );
    Ok(unsafe { File::from_raw_handle(handle) })
}
fn connected(file: &File) -> Result<bool> {
    if unsafe { ConnectNamedPipe(file.as_raw_handle(), std::ptr::null_mut()) } != 0 {
        return Ok(true);
    }
    match unsafe { GetLastError() } {
        ERROR_PIPE_CONNECTED => Ok(true),
        ERROR_PIPE_LISTENING | ERROR_NO_DATA => Ok(false),
        code => bail!(
            "Cannot connect helper: {}",
            std::io::Error::from_raw_os_error(code as i32)
        ),
    }
}
fn quote(value: &str) -> String {
    let mut result = String::from("\"");
    let mut slashes = 0;
    for c in value.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        result.extend(std::iter::repeat_n(
            '\\',
            if c == '"' { slashes * 2 + 1 } else { slashes },
        ));
        slashes = 0;
        result.push(c);
    }
    result.extend(std::iter::repeat_n('\\', slashes * 2));
    result.push('"');
    result
}
fn bootstrap(cancelled: &AtomicBool) -> Result<Client> {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let name = format!(r"\\.\pipe\OpenConnect-EZ-{nonce}");
    let mut control = pipe(&name)?;
    let exe = wide(std::env::current_exe()?);
    let parameters = wide(format!(
        "--privileged-helper {} {} {}",
        std::process::id(),
        quote(&name),
        nonce
    ));
    let verb = wide("runas");
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of_val(&info) as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = exe.as_ptr();
    info.lpParameters = parameters.as_ptr();
    info.nShow = SW_HIDE;
    ensure!(
        unsafe { ShellExecuteExW(&mut info) } != 0,
        "System authorization cancelled or failed: {}",
        std::io::Error::last_os_error()
    );
    let process = unsafe { File::from_raw_handle(info.hProcess) };
    let pid = unsafe { GetProcessId(process.as_raw_handle()) };
    let deadline = Instant::now() + Duration::from_secs(180);
    while !connected(&control)? {
        ensure!(
            !cancelled.load(Ordering::Acquire),
            "System authorization cancelled"
        );
        ensure!(Instant::now() < deadline, "System authorization timed out");
        ensure!(
            unsafe { WaitForSingleObject(process.as_raw_handle(), 0) } == WAIT_TIMEOUT,
            "Temporary helper exited during initialization"
        );
        thread::sleep(Duration::from_millis(20));
    }
    ensure!(
        peer(&control, false)? == pid,
        "Unexpected elevated helper process"
    );
    let mode = PIPE_READMODE_BYTE | PIPE_WAIT;
    ensure!(
        unsafe {
            SetNamedPipeHandleState(
                control.as_raw_handle(),
                &mode,
                std::ptr::null(),
                std::ptr::null(),
            )
        } != 0,
        "Cannot configure helper pipe"
    );
    ensure!(
        read_json::<String>(&mut control)? == nonce,
        "Helper greeting mismatch"
    );
    write_json(&mut control, &nonce)?;
    ensure!(
        read_json::<String>(&mut control)? == "ready",
        "Helper initialization failed"
    );
    Ok(Client {
        pipe: Arc::new(Mutex::new(control)),
        process,
    })
}
pub struct Client {
    pipe: Arc<Mutex<File>>,
    process: File,
}
impl Client {
    pub fn start(
        &mut self,
        profile: &crate::profile::Profile,
        token: &str,
    ) -> Result<Arc<Mutex<File>>> {
        rpc(
            &self.pipe,
            &Request::Start {
                profile: Box::new(profile.clone()),
                token: token.into(),
            },
        )?;
        Ok(self.pipe.clone())
    }
}
pub fn echo(pipe: &Mutex<File>) -> Result<bool> {
    Ok(rpc(pipe, &Request::Echo)?.echo)
}
pub fn send(pipe: &Mutex<File>, text: &str, secret: bool) -> Result<()> {
    rpc(
        pipe,
        &Request::Send {
            text: text.into(),
            secret,
        },
    )?;
    Ok(())
}
pub fn interrupt(pipe: &Mutex<File>) -> Result<()> {
    rpc(pipe, &Request::Interrupt)?;
    Ok(())
}
pub fn poll(pipe: &Mutex<File>) -> Result<Response> {
    rpc(pipe, &Request::Poll)
}
#[derive(Default)]
pub struct Manager {
    pub client: Option<Client>,
    pending: Option<Receiver<Result<Client, String>>>,
    pub error: Option<String>,
    cancelled: Arc<AtomicBool>,
}
impl Manager {
    pub fn begin(&mut self, ctx: &eframe::egui::Context) {
        if self.client.is_some() || self.pending.is_some() {
            return;
        }
        self.error = None;
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(receiver);
        let ctx = ctx.clone();
        let cancelled = self.cancelled.clone();
        thread::spawn(move || {
            let _ = sender.send(bootstrap(&cancelled).map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self) -> Option<String> {
        if self.client.as_ref().is_some_and(
            |c| unsafe { WaitForSingleObject(c.process.as_raw_handle(), 0) } != WAIT_TIMEOUT,
        ) {
            self.client = None;
            let error = "The temporary helper exited. Authorize again in Settings.".to_owned();
            self.error = Some(error.clone());
            return Some(error);
        }
        let result = self.pending.as_ref()?.try_recv().ok()?;
        self.pending = None;
        match result {
            Ok(client) => {
                self.client = Some(client);
                Some("System authorization ready for this app session".into())
            }
            Err(error) => {
                self.error = Some(error.clone());
                Some(error)
            }
        }
    }
    pub fn authorizing(&self) -> bool {
        self.pending.is_some()
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
fn elevated() -> Result<bool> {
    let mut token = std::ptr::null_mut();
    ensure!(
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } != 0,
        "Cannot check elevation"
    );
    let token = unsafe { File::from_raw_handle(token) };
    let mut value: TOKEN_ELEVATION = unsafe { std::mem::zeroed() };
    let mut size = 0;
    ensure!(
        unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenElevation,
                (&mut value as *mut TOKEN_ELEVATION).cast(),
                std::mem::size_of_val(&value) as u32,
                &mut size,
            )
        } != 0,
        "Cannot check elevation"
    );
    Ok(value.TokenIsElevated != 0)
}
unsafe extern "system" fn ignore_ctrl(_: u32) -> i32 {
    1
}
fn echo_mode(input: &File) -> Result<bool> {
    let mut mode = 0;
    ensure!(
        unsafe { GetConsoleMode(input.as_raw_handle(), &mut mode) } != 0,
        "Cannot check terminal echo; secret input is blocked"
    );
    Ok(mode & ENABLE_ECHO_INPUT != 0)
}
fn console_input(input: &File, text: &str, secret: bool) -> Result<()> {
    ensure!(
        !text.chars().any(char::is_control),
        "Enter one response without control characters"
    );
    ensure!(
        !secret || !echo_mode(input)?,
        "The terminal is still echoing input"
    );
    let text = Zeroizing::new(text.encode_utf16().chain(Some(13)).collect::<Vec<_>>());
    for character in text.iter() {
        let mut record: INPUT_RECORD = unsafe { std::mem::zeroed() };
        record.EventType = KEY_EVENT as u16;
        record.Event.KeyEvent = KEY_EVENT_RECORD {
            bKeyDown: 1,
            wRepeatCount: 1,
            wVirtualKeyCode: if *character == 13 { 13 } else { 0 },
            wVirtualScanCode: 0,
            uChar: KEY_EVENT_RECORD_0 {
                UnicodeChar: *character,
            },
            dwControlKeyState: 0,
        };
        let mut count = 0;
        ensure!(
            unsafe { WriteConsoleInputW(input.as_raw_handle(), &record, 1, &mut count) } != 0
                && count == 1,
            "Cannot send console input"
        );
    }
    Ok(())
}
struct Active {
    child: Child,
    status: PathBuf,
    consumed: usize,
    token: String,
    output: Receiver<Vec<u8>>,
}
impl Active {
    fn spawn(
        profile: &crate::profile::Profile,
        token: &str,
        engine: &crate::engine::Engine,
        input: &File,
        directory: &Path,
    ) -> Result<Self> {
        ensure!(
            token.len() == 32 && token.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid session token"
        );
        let status = directory.join(format!("{token}.status"));
        let assignments = profile.network.assignments()?;
        let args = engine.worker_args(profile.args()?, token)?;
        let (mut rh, mut wh) = (std::ptr::null_mut(), std::ptr::null_mut());
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 1,
        };
        ensure!(
            unsafe { CreatePipe(&mut rh, &mut wh, &attributes, 65536) } != 0,
            "Cannot create VPN output pipe"
        );
        let reader = unsafe { File::from_raw_handle(rh) };
        let writer = unsafe { File::from_raw_handle(wh) };
        ensure!(
            unsafe { SetHandleInformation(reader.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) } != 0,
            "Cannot protect output pipe"
        );
        let mut command = Command::new(&engine.binary);
        command
            .args(args)
            .stdin(Stdio::from(input.try_clone()?))
            .stdout(Stdio::from(writer.try_clone()?))
            .stderr(Stdio::from(writer));
        let mut root = vec![0u16; 32768];
        let count = unsafe { GetWindowsDirectoryW(root.as_mut_ptr(), root.len() as u32) };
        ensure!(
            count > 0 && (count as usize) < root.len(),
            "Cannot locate Windows system directory"
        );
        let system = PathBuf::from(String::from_utf16(&root[..count as usize])?);
        command
            .env_clear()
            .env("SystemRoot", &system)
            .env("WINDIR", &system)
            .env("ComSpec", system.join("System32/cmd.exe"))
            .env("OPENSSL_CONF", "NUL")
            .env("PATH", PathBuf::from(&system).join("System32"))
            .env("TEMP", directory)
            .env("TMP", directory)
            .env("OC_EZ_STATUS", &status)
            .env("OC_EZ_TOKEN", token)
            .env("OC_EZ_NETWORK", assignments.join("\n"))
            .current_dir(engine.binary.parent().context("Missing engine directory")?)
            .creation_flags(CREATE_UNICODE_ENVIRONMENT);
        let child = command
            .spawn()
            .context("Cannot launch bundled OpenConnect")?;
        drop(command);
        let (sender, output) = mpsc::sync_channel(64);
        thread::spawn(move || {
            let mut reader = reader;
            let mut buffer = [0; 4096];
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 || sender.send(buffer[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            status,
            consumed: 0,
            token: token.into(),
            output,
        })
    }
    fn poll(&mut self) -> Result<Response> {
        let mut response = Response::default();
        // JSON encodes each byte as a number; 32 KiB stays below MAX_FRAME.
        let mut drained = false;
        for _ in 0..8 {
            match self.output.try_recv() {
                Ok(bytes) => response.output.extend(bytes),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    drained = true;
                    break;
                }
            }
        }
        if let Ok(bytes) = fs::read(&self.status) {
            ensure!(bytes.len() <= 65536, "Invalid network status file");
            // Consume complete lines only: a concurrent script append may be partial.
            if let Some(end) = bytes.iter().rposition(|b| *b == b'\n')
                && end >= self.consumed
            {
                for state in bytes[self.consumed..=end].split(|c| *c == b'\n') {
                    if let Ok(state) = std::str::from_utf8(state)
                        && matches!(
                            state.trim(),
                            "connected" | "disconnected" | "reconnecting" | "stopping" | "failed"
                        )
                    {
                        response.output.extend(
                            format!("\x1eOC_EZ_{}:{}\x1f\r\n", self.token, state.trim()).as_bytes(),
                        );
                    }
                }
                self.consumed = end + 1;
            }
        }
        // Drain queued output before reporting exit to the UI.
        if response.output.is_empty() && drained {
            response.exit = self.child.try_wait()?.map(|s| s.code().unwrap_or(1) as u32);
        }
        Ok(response)
    }
    fn interrupt(&self) -> Result<()> {
        ensure!(
            unsafe { GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) } != 0,
            "Cannot interrupt OpenConnect"
        );
        Ok(())
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.interrupt();
            while self.child.try_wait().ok().flatten().is_none() {
                while self.output.try_recv().is_ok() {}
                thread::sleep(Duration::from_millis(20));
            }
        }
        let _ = fs::remove_file(&self.status);
    }
}
struct PrivateDirectory(PathBuf);
impl Drop for PrivateDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn private_directory() -> Result<PrivateDirectory> {
    // Resolve the machine-wide data folder through Windows, not user-controlled
    // TEMP/PROGRAMDATA environment variables. Disconnect hooks must survive
    // temporary-file cleanup throughout the helper's lifetime.
    let mut folder = [0u16; MAX_PATH as usize];
    ensure!(
        unsafe {
            SHGetFolderPathW(
                std::ptr::null_mut(),
                CSIDL_COMMON_APPDATA as i32,
                std::ptr::null_mut(),
                SHGFP_TYPE_CURRENT as u32,
                folder.as_mut_ptr(),
            )
        } >= 0,
        "Cannot locate the protected runtime storage"
    );
    let length = folder
        .iter()
        .position(|c| *c == 0)
        .context("Invalid runtime storage path")?;
    ensure!(length > 0, "Runtime storage path is empty");
    use std::os::windows::ffi::OsStringExt;
    let base = PathBuf::from(std::ffi::OsString::from_wide(&folder[..length]));
    ensure!(base.is_absolute(), "Runtime storage path must be absolute");
    let path = base.join(format!("oc-ez-root-{}", uuid::Uuid::new_v4().simple()));
    let security = descriptor("D:P(A;OICI;GA;;;SY)(A;OICI;GA;;;BA)")?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security,
        bInheritHandle: 0,
    };
    let success = unsafe { CreateDirectoryW(wide(&path).as_ptr(), &attributes) };
    unsafe {
        LocalFree(security);
    }
    ensure!(success != 0, "Cannot create private helper runtime");
    Ok(PrivateDirectory(path))
}
fn copy_tree(source: &Path, target: &Path) -> Result<()> {
    fs::create_dir(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "Engine runtime must not contain links or reparse points"
        );
        if meta.is_dir() {
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        } else {
            ensure!(meta.is_file(), "Invalid engine component");
            fs::copy(entry.path(), target.join(entry.file_name()))?;
        }
    }
    Ok(())
}
// Require an administrator-installed runtime. Snapshotting alone cannot make
// a user-writable executable or DLL trustworthy at an elevation boundary.
fn verify_installation(parent: u32, directory: &Path) -> Result<()> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, parent) };
    ensure!(!handle.is_null(), "Cannot inspect interface process");
    let process = unsafe { File::from_raw_handle(handle) };
    let mut image = vec![0u16; 32768];
    let mut length = image.len() as u32;
    ensure!(
        unsafe {
            QueryFullProcessImageNameW(process.as_raw_handle(), 0, image.as_mut_ptr(), &mut length)
        } != 0,
        "Cannot identify interface executable"
    );
    let image = PathBuf::from(String::from_utf16(&image[..length as usize])?);
    ensure!(
        image.canonicalize()? == std::env::current_exe()?.canonicalize()?,
        "Helper belongs to a different application copy"
    );
    let mut handle = std::ptr::null_mut();
    ensure!(
        unsafe {
            OpenProcessToken(
                process.as_raw_handle(),
                TOKEN_QUERY | TOKEN_DUPLICATE,
                &mut handle,
            )
        } != 0,
        "Cannot inspect interface token"
    );
    let primary = unsafe { File::from_raw_handle(handle) };
    ensure!(
        unsafe { DuplicateToken(primary.as_raw_handle(), SecurityImpersonation, &mut handle) } != 0,
        "Cannot inspect interface permissions"
    );
    let token = unsafe { File::from_raw_handle(handle) };
    fn protected(path: &Path, token: &File, content: bool) -> Result<()> {
        let mut size = 0;
        let info =
            OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        unsafe {
            GetFileSecurityW(
                wide(path).as_ptr(),
                info,
                std::ptr::null_mut(),
                0,
                &mut size,
            );
        }
        ensure!(size > 0, "Cannot inspect installation permissions");
        let mut storage = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
        ensure!(
            unsafe {
                GetFileSecurityW(
                    wide(path).as_ptr(),
                    info,
                    storage.as_mut_ptr().cast(),
                    size,
                    &mut size,
                )
            } != 0,
            "Cannot inspect installation permissions"
        );
        let mapping = GENERIC_MAPPING {
            GenericRead: FILE_GENERIC_READ,
            GenericWrite: FILE_GENERIC_WRITE,
            GenericExecute: FILE_GENERIC_EXECUTE,
            GenericAll: FILE_ALL_ACCESS,
        };
        let mut privileges = [0usize; 128];
        let mut privileges_size = std::mem::size_of_val(&privileges) as u32;
        let (mut granted, mut allowed) = (0, 0);
        ensure!(
            unsafe {
                AccessCheck(
                    storage.as_mut_ptr().cast(),
                    token.as_raw_handle(),
                    MAXIMUM_ALLOWED,
                    &mapping,
                    privileges.as_mut_ptr().cast(),
                    &mut privileges_size,
                    &mut granted,
                    &mut allowed,
                )
            } != 0,
            "Cannot verify installation permissions"
        );
        let mut forbidden = DELETE | WRITE_DAC | WRITE_OWNER;
        if path.is_dir() {
            forbidden |= FILE_DELETE_CHILD;
            if content {
                forbidden |= FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY;
            }
        } else {
            forbidden |= FILE_WRITE_DATA | FILE_APPEND_DATA;
        }
        ensure!(
            allowed != 0 && granted & forbidden == 0,
            "Install OpenConnect EZ with its installer before authorization. Runtime is writable by the interface user: {}",
            path.display()
        );
        Ok(())
    }
    let directory = directory.canonicalize()?;
    for ancestor in directory.ancestors() {
        protected(ancestor, &token, ancestor == directory)?;
    }
    fn tree(path: &Path, token: &File) -> Result<()> {
        protected(path, token, true)?;
        if path.is_dir() {
            for entry in fs::read_dir(path)? {
                tree(&entry?.path(), token)?;
            }
        }
        Ok(())
    }
    protected(&directory.join("openconnect-ez.exe"), &token, true)?;
    tree(&directory.join("engine"), &token)
}

pub fn run(args: &[String]) -> Result<()> {
    ensure!(
        elevated()?,
        "Temporary helper requires system authorization"
    );
    ensure!(args.len() == 3, "Invalid helper invocation");
    let parent: u32 = args[0].parse()?;
    ensure!(
        args[2].len() == 32
            && args[2].bytes().all(|c| c.is_ascii_hexdigit())
            && args[1] == format!(r"\\.\pipe\OpenConnect-EZ-{}", args[2]),
        "Invalid helper endpoint"
    );
    let mut control = OpenOptions::new().read(true).write(true).open(&args[1])?;
    ensure!(
        peer(&control, true)? == parent,
        "Unexpected interface process"
    );
    write_json(&mut control, &args[2])?;
    ensure!(
        read_json::<String>(&mut control)? == args[2],
        "Interface handshake mismatch"
    );
    let directory = private_directory()?;
    let source = std::env::current_exe()?
        .parent()
        .context("Missing installation directory")?
        .join("engine");
    verify_installation(
        parent,
        source.parent().context("Missing installation directory")?,
    )?;
    copy_tree(&source, &directory.0.join("engine"))?;
    let engine = crate::engine::Engine::from_runtime(&directory.0.join("engine"))?;
    ensure!(
        unsafe { AllocConsole() } != 0,
        "Cannot allocate OpenConnect console"
    );
    unsafe {
        ShowWindow(GetConsoleWindow(), SW_HIDE);
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
        SetConsoleCtrlHandler(Some(ignore_ctrl), 1);
    }
    let input = OpenOptions::new().read(true).write(true).open("CONIN$")?;
    write_json(&mut control, &"ready")?;
    let mut default_mode = 0;
    ensure!(
        unsafe { GetConsoleMode(input.as_raw_handle(), &mut default_mode) } != 0,
        "Cannot configure VPN console"
    );
    let mut active: Option<Active> = None;
    while let Ok(request) = read_json::<Request>(&mut control) {
        let response = (|| -> Result<Response> {
            let mut response = Response::default();
            match &request {
                Request::Start { profile, token } => {
                    ensure!(
                        active
                            .as_mut()
                            .is_none_or(|a| a.child.try_wait().ok().flatten().is_some()),
                        "A VPN session is already running"
                    );
                    active = None;
                    ensure!(
                        unsafe {
                            SetConsoleMode(input.as_raw_handle(), default_mode | ENABLE_ECHO_INPUT)
                        } != 0,
                        "Cannot reset VPN console"
                    );
                    unsafe {
                        FlushConsoleInputBuffer(input.as_raw_handle());
                    }
                    active = Some(Active::spawn(
                        profile,
                        token,
                        &engine,
                        &input,
                        &directory.0,
                    )?);
                }
                Request::Echo => response.echo = echo_mode(&input)?,
                Request::Send { text, secret } => {
                    ensure!(active.is_some(), "No VPN session");
                    console_input(&input, text, *secret)?;
                }
                Request::Interrupt => {
                    if let Some(a) = &active {
                        a.interrupt()?;
                    }
                }
                Request::Poll => {
                    if let Some(a) = &mut active {
                        response = a.poll()?;
                    }
                }
            }
            Ok(response)
        })()
        .unwrap_or_else(|e| Response {
            error: Some(format!("{e:#}")),
            ..Response::default()
        });
        write_json(&mut control, &response)?;
    }
    drop(active);
    unsafe {
        FreeConsole();
    }
    Ok(())
}
pub fn authorization_check() -> Result<()> {
    drop(bootstrap(&AtomicBool::new(false))?);
    Ok(())
}
pub fn smoke_check() -> Result<()> {
    let path = std::env::temp_dir().join(format!("oc-ez-frame-{}", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut stream = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)?;
        write_json(&mut stream, &"probe")?;
        use std::io::{Seek, SeekFrom};
        stream.seek(SeekFrom::Start(0))?;
        ensure!(
            read_json::<String>(&mut stream)? == "probe",
            "IPC framing mismatch"
        );
        Ok(())
    })();
    let _ = fs::remove_file(path);
    result
}
pub fn replace_file(source: &Path, destination: &Path) -> Result<()> {
    ensure!(
        unsafe {
            MoveFileExW(
                wide(source).as_ptr(),
                wide(destination).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } != 0,
        "Cannot replace profiles: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}
