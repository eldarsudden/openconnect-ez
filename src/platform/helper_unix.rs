//! A per-app elevated broker. No launchd job, installation, password capture,
//! arbitrary executable/argv RPC, or persistent credential cache.
use anyhow::{Context, Result, bail, ensure};
use portable_pty::{CommandBuilder, ExitStatus, PtySize, native_pty_system};
#[cfg(target_os = "macos")]
use security_framework::os::macos::code_signing::{
    Flags, GuestAttributes, SecCode, SecRequirement,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::{
            fs::DirBuilderExt,
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

const MAX_FRAME: usize = 256 * 1024;
#[cfg(target_os = "macos")]
const BOOTSTRAP_SCRIPT: &str =
    "on run argv\n do shell script (item 1 of argv) with administrator privileges\nend run";

fn write_json(stream: &mut UnixStream, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(bytes.len() <= MAX_FRAME, "Helper message is too large");
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(&bytes)?;
    Ok(())
}
fn read_json<T: DeserializeOwned>(stream: &mut UnixStream) -> Result<T> {
    let mut size = [0; 4];
    stream.read_exact(&mut size)?;
    let size = u32::from_be_bytes(size) as usize;
    ensure!(size <= MAX_FRAME, "Helper message is too large");
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// Kernel peer credentials, plus the same signed executable and exact process.
#[cfg(target_os = "macos")]
fn verify_peer(stream: &UnixStream, expected_uid: u32, expected_pid: Option<i32>) -> Result<()> {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: socket fd and pointers to initialized native credential fields.
    ensure!(
        unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } == 0,
        "Cannot identify helper peer"
    );
    ensure!(uid == expected_uid, "Unexpected helper peer user");
    let mut pid: libc::pid_t = 0;
    let mut size = std::mem::size_of_val(&pid) as libc::socklen_t;
    // SAFETY: LOCAL_PEERPID fills pid with the kernel-authenticated socket peer.
    ensure!(
        unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&mut pid as *mut libc::pid_t).cast(),
                &mut size,
            )
        } == 0,
        "Cannot identify helper peer process"
    );
    ensure!(
        expected_pid.is_none_or(|expected| expected == pid),
        "Unexpected helper peer process"
    );
    let exe = std::env::current_exe()?.canonicalize()?;
    let output = Command::new("/usr/bin/codesign")
        .args(["-d", "--verbose=4"])
        .arg(&exe)
        .output()?;
    ensure!(output.status.success(), "The app must be code signed");
    let signature = String::from_utf8_lossy(&output.stderr);
    let hash = signature
        .lines()
        .find_map(|line| line.strip_prefix("CDHash="))
        .context("Missing app code signature hash")?;
    ensure!(
        hash.len() >= 40 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid code signature hash"
    );
    let requirement: SecRequirement = format!("cdhash H\"{hash}\"").parse()?;
    let mut attributes = GuestAttributes::new();
    attributes.set_pid(pid);
    let code = SecCode::copy_guest_with_attribues(None, &attributes, Flags::NONE)?;
    code.check_validity(Flags::NONE, &requirement)
        .context("Helper peer signature mismatch")?;
    let peer_path = code
        .path(Flags::NONE)?
        .to_path()
        .context("Invalid peer executable path")?
        .canonicalize()?;
    // Security.framework returns the enclosing bundle for bundled code, and
    // the executable itself for unbundled code such as a cargo test binary.
    #[cfg(target_os = "macos")]
    let bundle = exe
        .ancestors()
        .find(|path| path.extension().is_some_and(|ext| ext == "app"));
    ensure!(
        peer_path == exe || bundle.is_some_and(|path| peer_path == path),
        "Helper belongs to a different app copy"
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn verify_peer(stream: &UnixStream, expected_uid: u32, expected_pid: Option<i32>) -> Result<()> {
    let mut credentials = std::mem::MaybeUninit::<libc::ucred>::uninit();
    let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    ensure!(
        unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                credentials.as_mut_ptr().cast(),
                &mut size,
            )
        } == 0,
        "Cannot identify helper peer"
    );
    let credentials = unsafe { credentials.assume_init() };
    ensure!(
        credentials.uid == expected_uid,
        "Unexpected helper peer user"
    );
    ensure!(
        expected_pid.is_none_or(|pid| pid == credentials.pid),
        "Unexpected helper peer process"
    );
    // An ordinary GUI cannot inspect /proc/root-pid/exe. It instead pins the
    // exact pkexec child PID and root UID. Root verifies the GUI executable too.
    if unsafe { libc::geteuid() } == 0 || expected_uid == unsafe { libc::geteuid() } {
        let peer = fs::read_link(format!("/proc/{}/exe", credentials.pid))?;
        ensure!(
            peer == std::env::current_exe()?.canonicalize()?,
            "Helper peer executable mismatch"
        );
    }
    Ok(())
}

// Pass the PTY and a private lifetime/status socket over the authenticated local
// connection. Both endpoints retain ownership only of their own descriptors.
fn send_fds(stream: &UnixStream, fds: &[RawFd; 2]) -> Result<()> {
    let mut byte = [1u8];
    let mut iov = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    // usize alignment meets cmsghdr alignment on macOS.
    let mut control = [0usize; 16];
    // SAFETY: all message pointers reference live, sufficiently sized storage;
    // CMSG helpers calculate ancillary offsets within that storage.
    unsafe {
        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = libc::CMSG_SPACE(std::mem::size_of_val(fds) as u32) as _;
        let header = libc::CMSG_FIRSTHDR(&msg);
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = libc::CMSG_LEN(std::mem::size_of_val(fds) as u32) as _;
        std::ptr::copy_nonoverlapping(fds.as_ptr(), libc::CMSG_DATA(header).cast(), 2);
        ensure!(
            libc::sendmsg(stream.as_raw_fd(), &msg, 0) == 1,
            "Cannot transfer the VPN terminal: {}",
            std::io::Error::last_os_error()
        );
    }
    Ok(())
}
fn receive_fds(stream: &mut UnixStream) -> Result<(File, UnixStream)> {
    let mut byte = [0u8];
    let mut iov = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut control = [0usize; 16];
    let mut received = Vec::<File>::new();
    // SAFETY: recvmsg initializes byte/control; ancillary lengths are checked
    // before dereferencing. Received descriptors immediately acquire RAII owners.
    unsafe {
        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = std::mem::size_of_val(&control) as _;
        ensure!(
            libc::recvmsg(stream.as_raw_fd(), &mut msg, 0) == 1,
            "Helper closed before creating the VPN terminal"
        );
        let mut header = libc::CMSG_FIRSTHDR(&msg);
        while !header.is_null() {
            if (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS {
                let size = ((*header).cmsg_len as usize).saturating_sub(libc::CMSG_LEN(0) as usize);
                for i in 0..size / std::mem::size_of::<RawFd>() {
                    let fd = *libc::CMSG_DATA(header).cast::<RawFd>().add(i);
                    let file = File::from_raw_fd(fd);
                    ensure!(
                        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) == 0,
                        "Cannot protect transferred descriptor"
                    );
                    received.push(file);
                }
            }
            header = libc::CMSG_NXTHDR(&msg, header);
        }
        ensure!(
            msg.msg_flags & libc::MSG_CTRUNC == 0,
            "Truncated helper descriptors"
        );
    }
    if byte[0] == 0 {
        let error: String = read_json(stream)?;
        bail!("{error}");
    }
    ensure!(
        byte[0] == 1 && received.len() == 2,
        "Invalid helper descriptor response"
    );
    let status = UnixStream::from(OwnedFd::from(received.pop().unwrap()));
    stream.write_all(&[1])?;
    Ok((received.pop().unwrap(), status))
}

#[derive(Serialize, Deserialize)]
struct Start {
    profile: crate::profile::Profile,
    token: String,
}
impl Start {
    fn command(&self, engine: &crate::engine::Engine) -> Result<CommandBuilder> {
        ensure!(
            self.token.len() == 32 && self.token.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid session token"
        );
        let mut args = engine.worker_args(self.profile.args()?, &self.token)?;
        let script = args
            .iter_mut()
            .find(|arg| arg.starts_with("--script="))
            .context("Missing network script")?;
        for assignment in self.profile.network.assignments()? {
            script.push(' ');
            script.push_str(&crate::engine::shell_quote(&assignment));
        }
        let mut command = CommandBuilder::new(&engine.binary);
        command.args(args);
        command.env_clear();
        for (key, value) in [
            ("TERM", "xterm"),
            (
                "LC_ALL",
                if cfg!(target_os = "linux") {
                    "C.UTF-8"
                } else {
                    "en_US.UTF-8"
                },
            ),
            (
                "LANG",
                if cfg!(target_os = "linux") {
                    "C.UTF-8"
                } else {
                    "en_US.UTF-8"
                },
            ),
            ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"),
            ("OPENSSL_CONF", "/dev/null"),
        ] {
            command.env(key, value);
        }
        command.cwd("/");
        Ok(command)
    }
}
#[derive(Serialize, Deserialize)]
struct Finished {
    code: u32,
    signal: Option<String>,
}

pub struct RemoteChild {
    stream: UnixStream,
    bytes: Vec<u8>,
    finished: Option<ExitStatus>,
}
impl RemoteChild {
    pub fn poll(&mut self) -> Result<Option<ExitStatus>> {
        if let Some(status) = &self.finished {
            return Ok(Some(status.clone()));
        }
        let mut buffer = [0; 1024];
        loop {
            match self.stream.read(&mut buffer) {
                Ok(0) => {
                    self.finished = Some(ExitStatus::with_signal("Privileged helper disconnected"));
                    break;
                }
                Ok(n) => {
                    self.bytes.extend_from_slice(&buffer[..n]);
                    ensure!(self.bytes.len() <= 4096, "Invalid helper exit status");
                    if self.bytes.len() >= 4 {
                        let size = u32::from_be_bytes(self.bytes[..4].try_into()?) as usize;
                        ensure!(size <= 4092, "Invalid helper exit status length");
                        if self.bytes.len() >= size + 4 {
                            let status: Finished =
                                serde_json::from_slice(&self.bytes[4..4 + size])?;
                            self.finished = Some(
                                status
                                    .signal
                                    .as_deref()
                                    .map(ExitStatus::with_signal)
                                    .unwrap_or_else(|| ExitStatus::with_exit_code(status.code)),
                            );
                            break;
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(self.finished.clone())
    }
}

pub struct Client {
    stream: UnixStream,
    exited: Receiver<bool>,
    _directory: PrivateDirectory,
}
impl Client {
    pub fn start(
        &mut self,
        profile: &crate::profile::Profile,
        token: &str,
    ) -> Result<(File, RemoteChild)> {
        write_json(
            &mut self.stream,
            &Start {
                profile: profile.clone(),
                token: token.into(),
            },
        )?;
        let (terminal, status) = receive_fds(&mut self.stream)?;
        status.set_nonblocking(true)?;
        Ok((
            terminal,
            RemoteChild {
                stream: status,
                bytes: Vec::new(),
                finished: None,
            },
        ))
    }
}
struct PrivateDirectory(PathBuf);
impl Drop for PrivateDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[cfg(target_os = "macos")]
fn launch_command(exe: &Path, pid: u32, uid: u32, path: &Path, nonce: &str) -> Result<String> {
    let values = [
        exe.to_str().context("App path is not UTF-8")?.to_owned(),
        "--privileged-helper".into(),
        pid.to_string(),
        uid.to_string(),
        path.to_str().context("Socket path is not UTF-8")?.into(),
        nonce.into(),
    ];
    Ok(format!(
        "exec /usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin LANG=en_US.UTF-8 {}",
        values
            .iter()
            .map(|value| crate::engine::shell_quote(value))
            .collect::<Vec<_>>()
            .join(" ")
    ))
}
struct AuthorizationRunner(Option<std::process::Child>);
impl Drop for AuthorizationRunner {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn accept_helper(listener: &UnixListener) -> Result<Option<UnixStream>> {
    match listener.accept() {
        Ok((stream, _)) => {
            // BSD may inherit the listener's nonblocking flag on accept.
            stream
                .set_nonblocking(false)
                .context("Cannot configure the accepted helper socket")?;
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            stream.set_write_timeout(Some(Duration::from_secs(5)))?;
            Ok(Some(stream))
        }
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn bootstrap(cancelled: &AtomicBool) -> Result<Client> {
    let directory = PrivateDirectory(
        std::env::temp_dir().join(format!("oc-ez-{}", uuid::Uuid::new_v4().simple())),
    );
    fs::DirBuilder::new().mode(0o700).create(&directory.0)?;
    let path = directory.0.join("helper.sock");
    let listener = UnixListener::bind(&path)?;
    listener.set_nonblocking(true)?;
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    #[cfg(target_os = "macos")]
    let command = launch_command(
        &std::env::current_exe()?,
        std::process::id(),
        unsafe { libc::getuid() },
        &path,
        &nonce,
    )?;
    #[cfg(target_os = "macos")]
    let authorization_command = {
        let mut launcher = Command::new("/usr/bin/osascript");
        launcher.args(["-e", BOOTSTRAP_SCRIPT, "--", &command]);
        launcher
    };
    #[cfg(target_os = "linux")]
    let authorization_command = {
        let exe = std::env::current_exe()?.canonicalize()?;
        verify_installed_runtime(exe.parent().context("Missing installation directory")?)?;
        let mut launcher = Command::new("/usr/bin/pkexec");
        launcher
            .arg(&exe)
            .arg("--privileged-helper")
            .arg(std::process::id().to_string())
            .arg(unsafe { libc::getuid() }.to_string())
            .arg(&path)
            .arg(&nonce);
        launcher
    };
    let mut runner = AuthorizationRunner(Some({
        let mut launcher = authorization_command;
        launcher
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("Cannot request system authorization")?
    }));
    let authorization = runner.0.as_mut().expect("authorization runner");
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        if cancelled.load(Ordering::Acquire) {
            let _ = authorization.kill();
            let _ = authorization.wait();
            bail!("System authorization cancelled");
        }
        if let Some(mut stream) = accept_helper(&listener)? {
            #[cfg(target_os = "macos")]
            let expected_pid = None;
            #[cfg(target_os = "linux")]
            let expected_pid = Some(authorization.id() as i32);
            verify_peer(&stream, 0, expected_pid).context("Cannot verify the elevated helper")?;
            let hello: String =
                read_json(&mut stream).context("Cannot read the helper greeting")?;
            ensure!(hello == nonce, "Helper handshake mismatch");
            write_json(&mut stream, &nonce)?;
            stream.set_read_timeout(Some(Duration::from_secs(30)))?;
            ensure!(
                read_json::<String>(&mut stream)
                    .context("Cannot initialize the private helper runtime")?
                    == "ready",
                "Helper initialization failed"
            );
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            // Reap the short-lived authorization runner when the helper exits.
            let mut authorization = runner.0.take().expect("authorization runner");
            let (exit_sender, exited) = mpsc::channel();
            thread::spawn(move || {
                let success = authorization.wait().is_ok_and(|status| status.success());
                let _ = exit_sender.send(success);
            });
            return Ok(Client {
                stream,
                exited,
                _directory: directory,
            });
        }
        if let Some(status) = authorization.try_wait()? {
            let mut error = String::new();
            if let Some(mut stderr) = authorization.stderr.take() {
                let _ = stderr.read_to_string(&mut error);
            }
            bail!(
                "System authorization cancelled or failed ({status}): {}",
                error.trim()
            );
        }
        if Instant::now() >= deadline {
            let _ = authorization.kill();
            let _ = authorization.wait();
            bail!("System authorization timed out");
        }
        thread::sleep(Duration::from_millis(50));
    }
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
            let _ = sender.send(bootstrap(&cancelled).map_err(|error| format!("{error:#}")));
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self) -> Option<String> {
        if let Some(client) = &self.client {
            let mut byte = [0u8];
            // SAFETY: MSG_PEEK checks EOF without consuming protocol data.
            let read = unsafe {
                libc::recv(
                    client.stream.as_raw_fd(),
                    byte.as_mut_ptr().cast(),
                    1,
                    libc::MSG_PEEK | libc::MSG_DONTWAIT,
                )
            };
            if read == 0 {
                self.client = None;
                let error = "The temporary helper exited. Authorize again in Settings.".to_owned();
                self.error = Some(error.clone());
                return Some(error);
            }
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

/// Snapshot the signed app into a root-owned 0700 directory before allowing
/// subsequent VPN starts. User-writable bundle files cannot be swapped later.
#[cfg(target_os = "macos")]
fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    fs::DirBuilder::new().mode(0o700).create(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        } else {
            bail!("The app bundle must not contain symlinks or special files");
        }
    }
    Ok(())
}
#[cfg(target_os = "macos")]
fn verify_bundle(bundle: &Path) -> Result<()> {
    ensure!(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(bundle)
            .status()?
            .success(),
        "App bundle signature verification failed"
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn verify_installed_runtime(directory: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    fn protected(path: &Path) -> Result<()> {
        let meta = fs::symlink_metadata(path)?;
        ensure!(
            !meta.file_type().is_symlink() && meta.uid() == 0 && meta.mode() & 0o022 == 0,
            "Run OpenConnect EZ from a root-owned installation before requesting authorization. For AppImage VPN setup, see docs/BUILDING.md. Untrusted path: {}",
            path.display()
        );
        Ok(())
    }
    let directory = directory.canonicalize()?;
    for ancestor in directory.ancestors() {
        protected(ancestor)?;
    }
    fn tree(path: &Path) -> Result<()> {
        protected(path)?;
        if path.is_dir() {
            for entry in fs::read_dir(path)? {
                tree(&entry?.path())?;
            }
        }
        Ok(())
    }
    protected(&directory.join("openconnect-ez"))?;
    tree(&directory.join("engine"))
}

// The network scripts are needed again on disconnect, potentially days after
// authorization. Do not put this runtime in TMPDIR: temporary-file cleaners
// may remove scripts that the running worker has not kept open.
#[cfg(target_os = "macos")]
fn snapshot_path() -> PathBuf {
    Path::new("/private/var/run").join(format!("oc-ez-root-{}", uuid::Uuid::new_v4().simple()))
}

/// Entrypoint is dispatched before eframe, Keychain and profile loading.
pub fn run(args: &[String]) -> Result<()> {
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "The temporary helper requires system authorization"
    );
    ensure!(args.len() == 4, "Invalid helper invocation");
    let pid: i32 = args[0].parse()?;
    let uid: u32 = args[1].parse()?;
    ensure!(
        pid > 1 && uid != 0,
        "The interface must run as an ordinary user"
    );
    // Validate the entire signed bundle before trusting its engine and scripts.
    let exe = std::env::current_exe()?;
    #[cfg(target_os = "macos")]
    let bundle = exe
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .context("Missing app bundle")?;
    #[cfg(target_os = "macos")]
    ensure!(
        bundle.extension().is_some_and(|ext| ext == "app"),
        "Run the helper from a signed .app bundle"
    );
    let mut stream = UnixStream::connect(&args[2])?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    verify_peer(&stream, uid, Some(pid))?;
    write_json(&mut stream, &args[3])?;
    ensure!(
        read_json::<String>(&mut stream)? == args[3],
        "Interface handshake mismatch"
    );
    #[cfg(target_os = "macos")]
    let (_snapshot, engine) = {
        let snapshot = PrivateDirectory(snapshot_path());
        fs::DirBuilder::new().mode(0o700).create(&snapshot.0)?;
        let trusted_bundle = snapshot.0.join("OpenConnect EZ.app");
        copy_tree(bundle, &trusted_bundle)?;
        verify_bundle(&trusted_bundle)?;
        let engine = crate::engine::Engine::from_contents(&trusted_bundle.join("Contents"))?;
        (snapshot, engine)
    };
    #[cfg(target_os = "linux")]
    let engine = {
        let directory = exe.parent().context("Missing installation directory")?;
        verify_installed_runtime(directory)?;
        crate::engine::Engine::from_runtime(&directory.join("engine"))?
    };
    write_json(&mut stream, &"ready")?;
    stream.set_read_timeout(None)?;
    serve(stream, &engine)
}
fn serve(mut stream: UnixStream, engine: &crate::engine::Engine) -> Result<()> {
    loop {
        let start = match read_json::<Start>(&mut stream) {
            Ok(start) => start,
            Err(error)
                if error.downcast_ref::<std::io::Error>().is_some_and(|e| {
                    matches!(
                        e.kind(),
                        std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
                    )
                }) =>
            {
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        let active = match start.command(engine).and_then(Active::spawn) {
            Ok(active) => active,
            Err(error) => {
                stream.write_all(&[0])?;
                write_json(&mut stream, &format!("Cannot start VPN: {error:#}"))?;
                continue;
            }
        };
        active.serve(&stream)?;
    }
}
struct Active {
    master: Box<dyn portable_pty::MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
}
impl Active {
    fn spawn(command: CommandBuilder) -> Result<Self> {
        let pair = native_pty_system().openpty(PtySize {
            rows: 48,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        let writer = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(command)?;
        drop(pair.slave);
        Ok(Self {
            master: pair.master,
            writer,
            child,
        })
    }
    fn interrupt(&mut self) {
        let _ = self.writer.write_all(b"\x03");
        let _ = self.writer.flush();
    }
    fn serve(mut self, stream: &UnixStream) -> Result<()> {
        let (mut status, remote_status) = UnixStream::pair()?;
        status.set_nonblocking(true)?;
        send_fds(
            stream,
            &[
                self.master.as_raw_fd().context("Missing PTY descriptor")?,
                remote_status.as_raw_fd(),
            ],
        )?;
        // Keep the sending endpoint alive until the GUI owns the received
        // descriptors; explicit acknowledgement also bounds incomplete handoff.
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut acknowledged = [0];
        (&*stream).read_exact(&mut acknowledged)?;
        ensure!(acknowledged == [1], "Terminal handoff was not acknowledged");
        stream.set_read_timeout(None)?;
        drop(remote_status);
        let mut cancelled = false;
        loop {
            if let Some(exit) = self.child.try_wait()? {
                // Exactly one small exit frame, into an otherwise empty socket.
                // Keep it nonblocking; a vanished peer must not delay cleanup.
                let _ = write_json(
                    &mut status,
                    &Finished {
                        code: exit.exit_code(),
                        signal: exit.signal().map(str::to_owned),
                    },
                );
                return Ok(());
            }
            if !cancelled {
                match status.read(&mut [0u8]) {
                    Ok(0) => cancelled = true,
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(_) => cancelled = true,
                }
                if cancelled {
                    self.interrupt();
                    // Drain output after the GUI disappears so a verbose cleanup
                    // hook cannot block on a full terminal buffer.
                    if let Ok(mut reader) = self.master.try_clone_reader() {
                        thread::spawn(move || {
                            let _ = std::io::copy(&mut reader, &mut std::io::sink());
                        });
                    }
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.interrupt();
            // Preserve the terminal until normal network cleanup finishes.
            let _ = self.child.wait();
        }
    }
}

/// Explicit manual diagnostic: opens macOS authorization, verifies a root peer
/// and its private signed runtime, then closes the idle helper without a VPN.
pub fn authorization_check() -> Result<()> {
    let Client {
        stream,
        exited,
        _directory,
    } = bootstrap(&AtomicBool::new(false))?;
    drop(stream);
    ensure!(
        exited.recv_timeout(Duration::from_secs(15))?,
        "The temporary helper did not exit cleanly"
    );
    Ok(())
}

/// Headless signed-bundle check: no elevation, Keychain access or VPN startup.
pub fn smoke_check() -> Result<()> {
    let (left, mut right) = UnixStream::pair()?;
    verify_peer(
        &left,
        unsafe { libc::geteuid() },
        Some(std::process::id() as i32),
    )?;
    let (mut original, peer) = UnixStream::pair()?;
    let file = File::open("/dev/null")?;
    send_fds(&left, &[file.as_raw_fd(), original.as_raw_fd()])?;
    let (_file, mut copied) = receive_fds(&mut right)?;
    let mut ack = [0];
    (&left).read_exact(&mut ack)?;
    ensure!(ack == [1], "Descriptor acknowledgement failed");
    peer.set_write_timeout(Some(Duration::from_secs(2)))?;
    copied.set_read_timeout(Some(Duration::from_secs(2)))?;
    (&peer).write_all(b"probe")?;
    let mut buffer = [0; 5];
    copied.read_exact(&mut buffer)?;
    ensure!(&buffer == b"probe", "Descriptor transfer failed");
    original.write_all(b"reply")?;
    let mut buffer = [0; 5];
    (&peer).read_exact(&mut buffer)?;
    ensure!(&buffer == b"reply", "Descriptor ownership failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_peer_and_descriptor_transfer() {
        smoke_check().unwrap();
        let (left, _) = UnixStream::pair().unwrap();
        assert!(verify_peer(&left, unsafe { libc::geteuid() } + 1, None).is_err());
        assert!(verify_peer(&left, unsafe { libc::geteuid() }, Some(-1)).is_err());
    }

    #[test]
    fn accepted_helper_waits_for_a_delayed_handshake() {
        let directory = PrivateDirectory(
            // macOS TMPDIR can exceed sockaddr_un.sun_path with a UUID suffix.
            Path::new("/tmp").join(format!("oc-ez-accept-{}", uuid::Uuid::new_v4())),
        );
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory.0)
            .unwrap();
        let path = directory.0.join("socket");
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let sender = thread::spawn(move || {
            let mut stream = UnixStream::connect(path).unwrap();
            thread::sleep(Duration::from_millis(100));
            write_json(&mut stream, &"delayed nonce").unwrap();
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut stream = loop {
            if let Some(stream) = accept_helper(&listener).unwrap() {
                break stream;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(read_json::<String>(&mut stream).unwrap(), "delayed nonce");
        sender.join().unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn foreign_process_signature_is_rejected() {
        let directory = PrivateDirectory(
            Path::new("/tmp").join(format!("oc-ez-peer-{}", uuid::Uuid::new_v4())),
        );
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory.0)
            .unwrap();
        let path = directory.0.join("socket");
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut child = Command::new("/usr/bin/python3").args(["-c", "import socket,sys; s=socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); s.recv(1)"]).arg(path).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("{error}"),
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        };
        let result = verify_peer(&stream, unsafe { libc::geteuid() }, Some(child.id() as i32));
        drop(stream);
        child.wait().unwrap();
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("signature mismatch")
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn launch_command_quotes_paths_and_never_uses_password_arguments() {
        let exe =
            "/Applications/Alice's $(touch /tmp/oc-ez-never).app/Contents/MacOS/openconnect-ez";
        #[cfg(target_os = "macos")]
        let command = launch_command(
            Path::new(exe),
            123,
            501,
            Path::new("/private/tmp/sock"),
            "nonce",
        )
        .unwrap();
        let quoted = command
            .strip_prefix(
                "exec /usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin LANG=en_US.UTF-8 ",
            )
            .unwrap();
        let output = Command::new("/bin/sh")
            .args(["-c", &format!("set -- {quoted}; printf '%s\\n' \"$@\"")])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{exe}\n--privileged-helper\n123\n501\n/private/tmp/sock\nnonce\n")
        );
        assert!(!command.contains(" password "));
    }

    #[test]
    fn framing_rejects_oversized_requests_and_untrusted_arguments() {
        let (mut left, mut right) = UnixStream::pair().unwrap();
        left.write_all(&((MAX_FRAME + 1) as u32).to_be_bytes())
            .unwrap();
        assert!(read_json::<Start>(&mut right).is_err());
        use std::os::unix::fs::PermissionsExt;
        let directory = PrivateDirectory(
            std::env::temp_dir().join(format!("oc-ez-frame-{}", uuid::Uuid::new_v4())),
        );
        let contents = directory.0.join("Contents");
        let share = contents.join("Resources/OpenConnect");
        fs::create_dir_all(&share).unwrap();
        fs::create_dir_all(contents.join("Helpers")).unwrap();
        for path in [
            contents.join("Helpers/openconnect-ez-library-worker"),
            share.join("vpnc-script"),
            share.join("vpnc-status.sh"),
        ] {
            fs::write(&path, "fixture").unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::write(share.join("ca-bundle.pem"), "fixture").unwrap();
        fs::write(
            share.join("manifest.json"),
            format!(r#"{{"openconnect":"{}"}}"#, crate::engine::version()),
        )
        .unwrap();
        let engine = crate::engine::Engine::from_contents(&contents).unwrap();
        let profile = crate::profile::Profile {
            server: "https://vpn.example.com".into(),
            ..Default::default()
        };
        assert!(
            Start {
                profile: profile.clone(),
                token: "bad;command".into()
            }
            .command(&engine)
            .is_err()
        );
        assert!(
            Start {
                profile: crate::profile::Profile {
                    protocol: "anyconnect --script=evil".into(),
                    ..profile
                },
                token: "a".repeat(32)
            }
            .command(&engine)
            .is_err()
        );
    }

    fn fixture() -> CommandBuilder {
        let mut command = CommandBuilder::new("/usr/bin/python3");
        command.args([
            "-u",
            "-c",
            r#"
import signal, sys, termios, time
def cleanup(signum, frame):
    print('CLEANUP', flush=True)
    sys.exit(0)
signal.signal(signal.SIGINT, cleanup)
print('ECHO_ON', flush=True)
input()
t = termios.tcgetattr(0)
t[3] &= ~termios.ECHO
termios.tcsetattr(0, termios.TCSANOW, t)
print('Password:', end=' ', flush=True)
assert input() == 'fixture-vpn'
print('\nВведите OTP-код', end=' ', flush=True)
assert input() == '123456'
print('\nCONNECTED_FIXTURE', flush=True)
while True: time.sleep(1)
"#,
        ]);
        command
    }
    fn until(terminal: &mut File, log: &mut crate::session_log::SessionLog, needle: &str) {
        // poll before blocking reads so regression tests always have a deadline.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !log.screen().contents().contains(needle) {
            assert!(Instant::now() < deadline, "Timed out waiting for {needle}");
            let mut fd = libc::pollfd {
                fd: terminal.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            if unsafe { libc::poll(&mut fd, 1, 50) } > 0 {
                let mut bytes = [0; 2048];
                let n = terminal.read(&mut bytes).unwrap();
                assert!(n > 0);
                log.process(&bytes[..n]);
            }
        }
    }

    #[test]
    fn transferred_pty_keeps_batch_otp_interrupt_and_multiple_connections() {
        let (server, mut client) = UnixStream::pair().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let worker = thread::spawn(move || {
            for _ in 0..2 {
                Active::spawn(fixture()).unwrap().serve(&server).unwrap();
            }
        });
        for _ in 0..2 {
            let (mut terminal, status) = receive_fds(&mut client).unwrap();
            status.set_nonblocking(true).unwrap();
            let mut remote = RemoteChild {
                stream: status,
                bytes: Vec::new(),
                finished: None,
            };
            let mut log = crate::session_log::SessionLog::new();
            until(&mut terminal, &mut log, "ECHO_ON");
            let mut attributes = unsafe { std::mem::zeroed::<libc::termios>() };
            assert_eq!(
                unsafe { libc::tcgetattr(terminal.as_raw_fd(), &mut attributes) },
                0
            );
            assert_ne!(attributes.c_lflag & libc::ECHO, 0);
            terminal.write_all(b"next\n").unwrap();
            until(&mut terminal, &mut log, "Password:");
            let mut batch = crate::batch::Login::new(
                crate::batch::Settings {
                    enabled: true,
                    otp_prompt: "Введите OTP-код".into(),
                    ..Default::default()
                },
                zeroize::Zeroizing::new("fixture-vpn".into()),
            )
            .unwrap();
            assert_eq!(
                batch
                    .advance(&log.screen().contents(), |password| {
                        assert_eq!(
                            unsafe { libc::tcgetattr(terminal.as_raw_fd(), &mut attributes) },
                            0
                        );
                        assert_eq!(attributes.c_lflag & libc::ECHO, 0);
                        terminal.write_all(password.as_bytes())?;
                        terminal.write_all(b"\n")?;
                        Ok(true)
                    })
                    .unwrap(),
                crate::batch::Event::PasswordSent
            );
            until(&mut terminal, &mut log, "Введите OTP-код");
            assert_eq!(
                batch
                    .advance(&log.screen().contents(), |_| panic!("OTP stays manual"))
                    .unwrap(),
                crate::batch::Event::ManualPrompt(crate::batch::Prompt::Otp)
            );
            terminal.write_all(b"123456\n").unwrap();
            until(&mut terminal, &mut log, "CONNECTED_FIXTURE");
            assert!(!log.contents().contains("fixture-vpn") && !log.contents().contains("123456"));
            terminal.write_all(b"\x03").unwrap();
            until(&mut terminal, &mut log, "CLEANUP");
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if let Some(status) = remote.poll().unwrap() {
                    assert!(status.success(), "{status}");
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "Timed out waiting for fixture cleanup exit"
                );
                thread::sleep(Duration::from_millis(20));
            }
        }
        worker.join().unwrap();
    }

    #[test]
    fn lost_gui_runs_cleanup_and_releases_the_helper_session() {
        let (server, mut client) = UnixStream::pair().unwrap();
        let (done_sender, done_receiver) = mpsc::channel();
        thread::spawn(move || {
            Active::spawn(fixture()).unwrap().serve(&server).unwrap();
            done_sender.send(()).unwrap();
        });
        let (mut terminal, status) = receive_fds(&mut client).unwrap();
        let mut log = crate::session_log::SessionLog::new();
        until(&mut terminal, &mut log, "ECHO_ON");
        drop(status);
        done_receiver.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn runtime_snapshot_is_outside_temporary_storage_and_uniquely_scoped() {
        let first = snapshot_path();
        let second = snapshot_path();
        assert_eq!(first.parent(), Some(Path::new("/private/var/run")));
        assert!(!first.starts_with(std::env::temp_dir()));
        assert_ne!(first, second);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn snapshot_rejects_symlinks_and_is_private() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let directory = PrivateDirectory(
            std::env::temp_dir().join(format!("oc-ez-copy-{}", uuid::Uuid::new_v4())),
        );
        fs::create_dir(&directory.0).unwrap();
        let source = directory.0.join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("file"), "fixture").unwrap();
        let target = directory.0.join("copy");
        copy_tree(&source, &target).unwrap();
        assert_eq!(
            fs::metadata(target).unwrap().permissions().mode() & 0o777,
            0o700
        );
        symlink("/etc/passwd", source.join("bad")).unwrap();
        assert!(copy_tree(&source, &directory.0.join("rejected")).is_err());
    }
}
