use crate::{
    certificate::Approver,
    connection::{ConnectionState, Decoded, Decoder},
};
use anyhow::{Result, bail};
use std::{
    fs::File,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
};
pub const ADMINISTRATOR_PROMPT: &str = "macOS administrator password: ";
pub enum Output {
    Bytes(Vec<u8>),
    Error(String),
    State(ConnectionState),
    CertificatePrompt,
}
pub struct Session {
    pipe: Arc<Mutex<File>>,
    sender: Sender<Output>,
    pub output: Receiver<Output>,
    decoder: Decoder,
    approver: Option<Approver>,
    pub stopping: bool,
}
impl Session {
    pub fn start(
        profile: &crate::profile::Profile,
        helper: &mut crate::helper::Client,
        trust_host: Option<String>,
        _: &eframe::egui::Context,
    ) -> Result<Self> {
        let token = uuid::Uuid::new_v4().simple().to_string();
        let pipe = helper.start(profile, &token)?;
        let (sender, output) = mpsc::channel();
        Ok(Self {
            pipe,
            sender,
            output,
            decoder: Decoder::new(&token),
            approver: trust_host.map(Approver::new),
            stopping: false,
        })
    }
    pub fn send(&mut self, text: &str, secret: bool) -> Result<()> {
        if self.stopping {
            bail!("The session is stopping");
        }
        crate::helper::send(&self.pipe, text, secret)
    }
    pub fn send_secret_if_hidden(&mut self, text: &str) -> Result<bool> {
        if crate::helper::echo(&self.pipe)? {
            return Ok(false);
        }
        self.send(text, true)?;
        Ok(true)
    }
    pub fn interrupt(&mut self) -> Result<()> {
        crate::helper::interrupt(&self.pipe)?;
        self.stopping = true;
        Ok(())
    }
    pub fn poll_exit(&mut self) -> Result<Option<portable_pty::ExitStatus>> {
        let response = match crate::helper::poll(&self.pipe) {
            Ok(response) => response,
            Err(error) => {
                let _ = self.sender.send(Output::Error(error.to_string()));
                return Err(error);
            }
        };
        for event in self.decoder.push(&response.output) {
            let event = match event {
                Decoded::Text(bytes) => Output::Bytes(bytes),
                Decoded::State(state) => Output::State(state),
            };
            let _ = self.sender.send(event);
        }
        if self
            .approver
            .as_mut()
            .is_some_and(|a| a.push(&response.output))
        {
            let _ = self.sender.send(Output::CertificatePrompt);
        }
        Ok(response.exit.map(portable_pty::ExitStatus::with_exit_code))
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = crate::helper::interrupt(&self.pipe);
    }
}
