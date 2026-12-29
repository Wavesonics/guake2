//! Downloads a release tarball and runs its installer.

use super::{Release, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Stdio};
use tempfile::TempDir;

const TIMEOUT_SECS: u64 = 120;
const MAX_TARBALL_BYTES: u64 = 100 * 1024 * 1024;

/// Download `release`, verify its checksum and run its installer. Blocks until
/// done. Only the program and its launcher are replaced.
pub fn install(release: &Release) -> Result<()> {
    let tarball = download(&release.url)?;
    if !sha256_hex(&tarball).eq_ignore_ascii_case(&release.sha256) {
        return Err("The download does not match its checksum".into());
    }

    let dir = TempDir::new().map_err(|e| format!("Could not create a temporary folder: {e}"))?;
    unpack(&tarball, dir.path())?;
    let script =
        dir.path().join(format!("guake2-{}-x86_64-linux", release.version)).join("install.sh");
    run_installer(&script, &dir.path().join("install.log"))
}

fn download(url: &str) -> Result<Vec<u8>> {
    super::http_agent(TIMEOUT_SECS)
        .get(url)
        .call()
        .and_then(|mut response| {
            response.body_mut().with_config().limit(MAX_TARBALL_BYTES).read_to_vec()
        })
        .map_err(|e| format!("Download failed: {e}"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unpack(tarball: &[u8], dir: &Path) -> Result<()> {
    let archive = dir.join("guake2.tar.gz");
    fs::write(&archive, tarball).map_err(|e| format!("Could not save the download: {e}"))?;
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(dir)
        .status()
        .map_err(|e| format!("Could not run tar: {e}"))?;
    if !status.success() {
        return Err("Could not unpack the download".into());
    }
    Ok(())
}

/// Output goes to a file rather than a pipe: if guake2 is killed, a broken pipe
/// would stop the script halfway.
fn run_installer(script: &Path, log: &Path) -> Result<()> {
    let (stdout, stderr) = File::create(log)
        .and_then(|file| Ok((file.try_clone()?, file)))
        .map_err(|e| format!("Could not create the install log: {e}"))?;
    let mut command = Command::new("sh");
    command.arg(script).arg("--update");
    let status = command
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .status()
        .map_err(|e| format!("Could not run the installer: {e}"))?;
    if status.success() {
        return Ok(());
    }

    let output = fs::read_to_string(log).unwrap_or_default();
    let reason = output.lines().rfind(|line| !line.trim().is_empty());
    Err(format!("Install failed: {}", reason.map_or_else(|| status.to_string(), str::to_string)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;

    /// Serve one response and return its URL.
    fn serve(status: &'static str, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/guake2.tar.gz", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        });
        url
    }

    /// A release tarball whose `install.sh` is `script`.
    fn tarball(dir: &Path, script: &str) -> Vec<u8> {
        let name = "guake2-9.9.9-x86_64-linux";
        fs::create_dir(dir.join(name)).unwrap();
        fs::write(dir.join(name).join("install.sh"), script).unwrap();
        let out = dir.join("out.tar.gz");
        let status = Command::new("tar")
            .arg("-czf")
            .arg(&out)
            .arg("-C")
            .arg(dir)
            .arg(name)
            .status()
            .unwrap();
        assert!(status.success());
        fs::read(out).unwrap()
    }

    fn release(url: String, sha256: String) -> Release {
        Release { version: "9.9.9".into(), url, sha256, page_url: String::new() }
    }

    /// A release whose installer records its arguments, and that record's path.
    fn recording_release(dir: &TempDir) -> (Release, PathBuf) {
        let args = dir.path().join("args");
        let script = format!("echo \"$@\" > '{}'\n", args.display());
        let body = tarball(dir.path(), &script);
        let sha256 = sha256_hex(&body);
        (release(serve("200 OK", body), sha256), args)
    }

    #[test]
    fn hashes_as_lowercase_hex() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn runs_the_installer() {
        let dir = TempDir::new().unwrap();
        let (release, args) = recording_release(&dir);
        install(&release).unwrap();
        assert_eq!(fs::read_to_string(args).unwrap(), "--update\n");
    }

    #[test]
    fn digest_mismatch_does_not_run_the_installer() {
        let dir = TempDir::new().unwrap();
        let (mut release, args) = recording_release(&dir);
        release.sha256 = "0".repeat(64);
        let error = install(&release).unwrap_err();
        assert!(error.contains("checksum"), "{error}");
        assert!(!args.exists());
    }

    #[test]
    fn installer_failure_is_reported() {
        let dir = TempDir::new().unwrap();
        let body = tarball(dir.path(), "echo boom >&2\nexit 1\n");
        let sha256 = sha256_hex(&body);
        let error = install(&release(serve("200 OK", body), sha256)).unwrap_err();
        assert!(error.contains("boom"), "{error}");
    }

    #[test]
    fn server_error_is_reported() {
        let url = serve("404 Not Found", Vec::new());
        assert!(install(&release(url, String::new())).is_err());
    }
}
