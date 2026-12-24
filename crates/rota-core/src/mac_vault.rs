//! A signed helper owns saved Keychain items across macOS app updates.
use std::io;
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use core_foundation::{base::TCFType, data::CFData, url::CFURL};
use security_framework::os::macos::code_signing::{Flags, GuestAttributes, SecCode, SecRequirement, SecStaticCode};
use serde::{Deserialize, Serialize};

use crate::vault::{KeyringVault, Vault, in_turn};
use crate::{Error, Result};

#[derive(Serialize, Deserialize)]
enum Request {
    Get(String),
    Set(String, String),
    Delete(String),
}

fn failure(_: impl std::fmt::Display) -> Error {
    Error::Vault("Couldn't communicate with the signed Rota Keychain helper.".into())
}

fn requirement(identifier: &str, cert: &str) -> Result<SecRequirement> {
    if cert.len() != 40 || !cert.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Vault("Invalid Rota signing certificate pin.".into()));
    }
    format!(r#"identifier "{identifier}" and certificate leaf = H"{cert}""#)
        .parse()
        .map_err(failure)
}

// Authenticate the process on this socket. A PID alone can be reused.
fn verify(stream: &UnixStream, requirement: &SecRequirement) -> Result<()> {
    let mut token = [0u8; 32];
    let mut size = token.len() as libc::socklen_t;
    // SAFETY: the socket remains open and the buffer is sized for Darwin's audit_token_t.
    let status = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERTOKEN,
            token.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 || size as usize != token.len() {
        return Err(Error::Vault("Couldn't identify the Keychain connection.".into()));
    }
    let token = CFData::from_buffer(&token);
    let mut attrs = GuestAttributes::new();
    attrs.set_audit_token(token.as_concrete_TypeRef());
    let code = SecCode::copy_guest_with_attribues(None, &attrs, Flags::NONE).map_err(failure)?;
    code.check_validity(Flags::NONE, requirement)
        .map_err(|_| Error::Vault("Rota Keychain signature verification failed.".into()))
}

pub struct MacVault {
    pub helper: std::path::PathBuf,
    pub certificate: &'static str,
}

impl MacVault {
    fn request(&self, request: Request) -> Result<Option<String>> {
        let expected = requirement("com.jccoder.rota.keychain", self.certificate)?;
        let url = CFURL::from_path(&self.helper, false).ok_or_else(|| failure("path"))?;
        SecStaticCode::from_path(&url, Flags::NONE)
            .and_then(|code| code.check_validity(Flags::NONE, &expected))
            .map_err(|_| Error::Vault("Rota's Keychain helper is missing or has an invalid signature.".into()))?;

        // macOS limits socket paths to 104 bytes. Use a short private directory.
        let dir = tempfile::tempdir_in("/tmp").map_err(failure)?;
        let path = dir.path().join("vault");
        let listener = UnixListener::bind(&path).map_err(failure)?;
        listener.set_nonblocking(true).map_err(failure)?;
        let mut child = Command::new(&self.helper)
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(failure)?;

        let result = (|| {
            let deadline = Instant::now() + Duration::from_secs(10);
            let stream = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock
                            && Instant::now() < deadline
                            && child.try_wait().map_err(failure)?.is_none() =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => return Err(failure(e)),
                }
            };
            // Darwin inherits the listener’s nonblocking mode on accept.
            stream.set_nonblocking(false).map_err(failure)?;
            verify(&stream, &expected)?;
            serde_json::to_writer(&stream, &request).map_err(failure)?;
            stream.shutdown(Shutdown::Write).map_err(failure)?;
            let response: std::result::Result<Option<String>, String> =
                serde_json::from_reader(&stream).map_err(failure)?;
            response.map_err(Error::Vault)
        })();
        if result.is_err() {
            let _ = child.kill();
        }
        let status = child.wait().map_err(failure)?;
        if result.is_ok() && !status.success() {
            return Err(failure(status));
        }
        result
    }
}

impl Vault for MacVault {
    fn get(&self, id: &str) -> Result<Option<String>> {
        // Each request runs in its own helper process, so the turns are taken here.
        in_turn(id, || self.request(Request::Get(id.into())))
    }
    fn set(&self, id: &str, secret: &str) -> Result<()> {
        in_turn(id, || self.request(Request::Set(id.into(), secret.into()))).map(|_| ())
    }
    fn delete(&self, id: &str) -> Result<()> {
        in_turn(id, || self.request(Request::Delete(id.into()))).map(|_| ())
    }
}

pub fn serve(path: &Path, cert: &str) -> Result<()> {
    let stream = UnixStream::connect(path).map_err(failure)?;
    verify(&stream, &requirement("com.jccoder.rota", cert)?)?;
    let request = serde_json::from_reader(&stream).map_err(failure)?;
    let vault = KeyringVault::new("Rota");
    let response = match request {
        Request::Get(id) => vault.get(&id),
        Request::Set(id, secret) => vault.set(&id, &secret).map(|_| None),
        Request::Delete(id) => vault.delete(&id).map(|_| None),
    }
    .map_err(|_| "Keychain access failed. Check that your login keychain is unlocked and allow Rota access.");
    serde_json::to_writer(&stream, &response).map_err(failure)
}
