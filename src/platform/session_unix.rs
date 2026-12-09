use crate::certificate::Approver;
use crate::connection::{ConnectionState, Decoded, Decoder};
use anyhow::{Context, Result, bail};
#[cfg(test)]
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    fs::File,
    io::{Read, Write},
    os::fd::AsRawFd,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

pub const ADMINISTRATOR_PROMPT: &str = "macOS administrator password: ";

pub enum Output {
    Bytes(Vec<u8>),
    Error(String),
    State(ConnectionState),
    CertificatePrompt,
}

pub struct Session {
    // Keep the terminal alive until the process exits, including while disconnecting.
    master: Terminal,
    writer: Box<dyn Write + Send>,
    child: Process,
    pub output: Receiver<Output>,
    pub stopping: bool,
}

enum Terminal {
    #[cfg(test)]
    Local(Box<dyn MasterPty + Send>),
    Remote(File),
}
impl Terminal {
    fn fd(&self) -> Option<i32> {
        match self {
            #[cfg(test)]
            Self::Local(master) => master.as_raw_fd(),
            Self::Remote(file) => Some(file.as_raw_fd()),
        }
    }
}
enum Process {
    #[cfg(test)]
    Local(Box<dyn Child + Send + Sync>),
    Remote(crate::helper::RemoteChild),
}
impl Process {
    fn try_wait(&mut self) -> Result<Option<portable_pty::ExitStatus>> {
        match self {
            #[cfg(test)]
            Self::Local(child) => Ok(child.try_wait()?),
            Self::Remote(child) => child.poll(),
        }
    }
}
impl Session {
    pub fn start(
        profile: &crate::profile::Profile,
        helper: &mut crate::helper::Client,
        trust_host: Option<String>,
        ctx: &eframe::egui::Context,
    ) -> Result<Self> {
        let token = uuid::Uuid::new_v4().simple().to_string();
        let (terminal, child) = helper.start(profile, &token)?;
        let reader = terminal.try_clone()?;
        let writer = terminal.try_clone()?;
        Ok(Self::with_terminal(
            Terminal::Remote(terminal),
            Box::new(reader),
            Box::new(writer),
            Process::Remote(child),
            Some(Decoder::new(&token)),
            trust_host.map(Approver::new),
            Some(ctx.clone()),
        ))
    }

    #[cfg(test)]
    fn spawn(command: CommandBuilder) -> Result<Self> {
        Self::spawn_with_decoder(command, None, None, None)
    }

    #[cfg(test)]
    fn spawn_with_decoder(
        command: CommandBuilder,
        decoder: Option<Decoder>,
        approver: Option<Approver>,
        repaint: Option<eframe::egui::Context>,
    ) -> Result<Self> {
        let pair = native_pty_system().openpty(PtySize {
            rows: 48,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        let reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let child = pair
            .slave
            .spawn_command(command)
            .context("Cannot launch the VPN process")?;
        drop(pair.slave);
        Ok(Self::with_terminal(
            Terminal::Local(pair.master),
            reader,
            writer,
            Process::Local(child),
            decoder,
            approver,
            repaint,
        ))
    }

    fn with_terminal(
        master: Terminal,
        mut reader: Box<dyn Read + Send>,
        writer: Box<dyn Write + Send>,
        child: Process,
        mut decoder: Option<Decoder>,
        mut approver: Option<Approver>,
        repaint: Option<eframe::egui::Context>,
    ) -> Self {
        let (sender, output) = mpsc::sync_channel(64);
        thread::spawn(move || {
            let mut buffer = [0; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        let events = if let Some(decoder) = &mut decoder {
                            decoder.push(&buffer[..n])
                        } else {
                            vec![Decoded::Text(buffer[..n].to_vec())]
                        };
                        for event in events {
                            let event = match event {
                                Decoded::Text(bytes) => Output::Bytes(bytes),
                                Decoded::State(state) => Output::State(state),
                            };
                            if sender.send(event).is_err() {
                                return;
                            }
                        }
                        if let Some(ctx) = &repaint {
                            // Batch noisy output rather than painting for every read.
                            ctx.request_repaint_after(Duration::from_millis(100));
                        }
                        if approver.as_mut().is_some_and(|a| a.push(&buffer[..n]))
                            && sender.send(Output::CertificatePrompt).is_err()
                        {
                            return;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => {
                        // PTYs commonly signal EOF using EIO after the child exits.
                        if error.raw_os_error() != Some(libc::EIO) {
                            let _ = sender.send(Output::Error(error.to_string()));
                        }
                        break;
                    }
                }
            }
            if let Some(ctx) = &repaint {
                ctx.request_repaint();
            }
        });
        Self {
            master,
            writer,
            child,
            output,
            stopping: false,
        }
    }

    pub fn send(&mut self, text: &str, secret: bool) -> Result<()> {
        if self.stopping {
            bail!("The session is stopping");
        }
        if text.chars().any(char::is_control) {
            bail!("Enter a single response without control characters");
        }
        if secret && self.echo_enabled()? {
            bail!(
                "The terminal is still echoing input. Wait for a password prompt, or turn off ‘Secret’ for a non-secret response."
            );
        }
        self.writer.write_all(text.as_bytes())?;
        self.writer.write_all(b"\n")?;
        self.writer.flush()?;
        Ok(())
    }

    pub fn send_secret_if_hidden(&mut self, text: &str) -> Result<bool> {
        if self.echo_enabled()? {
            return Ok(false);
        }
        self.send(text, true)?;
        Ok(true)
    }

    fn echo_enabled(&self) -> Result<bool> {
        let fd = self
            .master
            .fd()
            .context("Cannot check terminal echo; secret input is blocked")?;
        let mut termios = std::mem::MaybeUninit::<libc::termios>::uninit();
        // SAFETY: fd belongs to the live master PTY; tcgetattr initializes termios on success.
        if unsafe { libc::tcgetattr(fd, termios.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error()).context("Cannot check terminal echo");
        }
        Ok(unsafe { termios.assume_init() }.c_lflag & libc::ECHO != 0)
    }

    pub fn interrupt(&mut self) -> Result<()> {
        // Terminal-generated SIGINT reaches OpenConnect, which runs the
        // network script's disconnect cleanup itself.
        self.writer.write_all(b"\x03")?;
        self.writer.flush()?;
        self.stopping = true;
        Ok(())
    }

    pub fn poll_exit(&mut self) -> Result<Option<portable_pty::ExitStatus>> {
        self.child.try_wait()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Also interrupt if the broker disappeared while its VPN child survives.
        let _ = self.writer.write_all(b"\x03");
        let _ = self.writer.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait_for(session: &Session, needle: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut output = String::new();
        while Instant::now() < deadline {
            if let Ok(Output::Bytes(bytes)) =
                session.output.recv_timeout(Duration::from_millis(100))
            {
                output.push_str(&String::from_utf8_lossy(&bytes));
                if output.contains(needle) {
                    return;
                }
            }
        }
        panic!("Timed out waiting for {needle:?}; received {output:?}");
    }

    #[test]
    fn batch_pty_retries_the_password_once_then_waits_for_manual_input() {
        let mut command = CommandBuilder::new("/usr/bin/python3");
        command.args([
            "-u",
            "-c",
            r#"
import sys, termios
t = termios.tcgetattr(0)
t[3] &= ~termios.ECHO
termios.tcsetattr(0, termios.TCSANOW, t)
for prompt, expected in [
    ('macOS administrator password:', 'fixture-admin'),
    ('Password:', 'fixture-vpn'),
    ('Login error.\nPassword:', 'fixture-vpn'),
    ('Login error.\nPassword:', 'fixture-retry'),
    ('Response:', '123456'),
]:
    print(prompt, end=' ', flush=True)
    answer = input()
    print('', flush=True)
    if answer != expected:
        sys.exit(1)
print('AUTH_DONE', flush=True)
"#,
        ]);
        let mut session = Session::spawn(command).unwrap();
        let mut terminal = crate::session_log::SessionLog::new();
        let mut batch = crate::batch::Login::new(
            crate::batch::Settings {
                enabled: true,
                ..Default::default()
            },
            zeroize::Zeroizing::new("fixture-vpn".into()),
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let (mut admin_sent, mut password_sent, mut otp_sent) = (false, 0, false);
        let mut retry_sent = false;
        let mut manual_password_sent = false;
        loop {
            assert!(
                Instant::now() < deadline,
                "Timed out during fixture authentication"
            );
            if let Ok(Output::Bytes(bytes)) = session.output.recv_timeout(Duration::from_millis(20))
            {
                terminal.process(&bytes);
            }
            let screen = terminal.screen().contents();
            match batch
                .advance(&screen, |password| session.send_secret_if_hidden(password))
                .unwrap()
            {
                crate::batch::Event::PasswordSent => password_sent += 1,
                crate::batch::Event::PasswordRetried => {
                    assert_eq!(password_sent, 1);
                    assert!(!retry_sent);
                    retry_sent = true;
                }
                crate::batch::Event::ManualPrompt(crate::batch::Prompt::Otp) => {
                    assert_eq!(password_sent, 1);
                    assert!(manual_password_sent);
                    session.send("123456", true).unwrap();
                    batch.manual_response(&screen);
                    otp_sent = true;
                }
                crate::batch::Event::ManualPrompt(crate::batch::Prompt::PasswordRetry) => {
                    assert_eq!(password_sent, 1);
                    assert!(retry_sent);
                    assert!(!manual_password_sent);
                    session.send("fixture-retry", true).unwrap();
                    batch.manual_response(&screen);
                    manual_password_sent = true;
                }
                crate::batch::Event::None => {}
            }
            if screen.trim_end().ends_with("macOS administrator password:") && !admin_sent {
                assert_eq!(password_sent, 0);
                assert!(!otp_sent);
                session.send("fixture-admin", true).unwrap();
                batch.manual_response(&screen);
                admin_sent = true;
            }
            assert!(
                !screen.contains("fixture-admin")
                    && !screen.contains("fixture-vpn")
                    && !screen.contains("fixture-retry")
                    && !screen.contains("123456"),
                "Secrets must not be echoed"
            );
            if screen.contains("AUTH_DONE") {
                break;
            }
        }
        assert!(admin_sent && otp_sent);
        assert_eq!(password_sent, 1);
        loop {
            if let Some(status) = session.poll_exit().unwrap() {
                assert!(status.success(), "{status}");
                break;
            }
            assert!(Instant::now() < deadline, "Fixture did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn pty_blocks_echoed_secrets_and_delivers_interrupt_for_cleanup() {
        let mut command = CommandBuilder::new("/usr/bin/python3");
        command.args([
            "-u",
            "-c",
            r#"
import signal, sys, termios, time
def stop(signum, frame):
    print('CLEANUP', flush=True)
    sys.exit(0)
signal.signal(signal.SIGINT, stop)
print('ECHO_ON', flush=True)
input()
t = termios.tcgetattr(0)
t[3] &= ~termios.ECHO
termios.tcsetattr(0, termios.TCSANOW, t)
print('PASSWORD:', flush=True)
response = input()
print('ACCEPTED' if response == 'test-secret' else 'WRONG', flush=True)
while True: time.sleep(1)
"#,
        ]);
        let mut session = Session::spawn(command).unwrap();
        wait_for(&session, "ECHO_ON");
        assert!(session.send("test-secret", true).is_err());
        session.send("next", false).unwrap();
        wait_for(&session, "PASSWORD:");
        session.send("test-secret", true).unwrap();
        wait_for(&session, "ACCEPTED");
        session.interrupt().unwrap();
        wait_for(&session, "CLEANUP");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = session.poll_exit().unwrap() {
                assert!(status.success(), "{status}");
                break;
            }
            assert!(Instant::now() < deadline, "Child did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }
}
