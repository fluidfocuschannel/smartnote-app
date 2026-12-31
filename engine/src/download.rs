//! Fetches the model once, and keeps it only if its fingerprint is right.
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Pinned to one version of the file, so it can't change under us.
pub const MODEL_URL: &str = "https://huggingface.co/unsloth/SmolLM2-360M-Instruct-GGUF/resolve/391ed11137586e383b1be0fab9acf01d282c2e11/SmolLM2-360M-Instruct-Q4_K_M.gguf";
pub const MODEL_SHA256: &str = "16c7f1667fea34bacad196a57b548effcb37614db4ab5677a20c8c7b823b9e63";
/// The real file is about 271 MB. Refuse to fill the disk with anything else.
const MAX_BYTES: u64 = 400_000_000;

pub fn model_path(dir: &Path) -> PathBuf {
    dir.join("smollm2-360m-instruct-q4_k_m.gguf")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn fingerprint(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(hex(&hash.finalize()));
        }
        hash.update(&buf[..n]);
    }
}

/// Downloads `url` to `to`. A stopped download carries on from where it was.
/// `progress` gets the bytes so far and the total, when the server says it.
pub fn fetch(
    url: &str,
    sha256: &str,
    to: &Path,
    stop: &AtomicBool,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let part = to.with_extension("part");
    let have = fs::metadata(&part).map_or(0, |m| m.len());
    let https_only = url.starts_with("https://");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(https_only)
        .timeout_connect(Some(Duration::from_secs(20)))
        // Without this a lost connection could leave the download hanging.
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .http_status_as_error(false)
        .build()
        .into();
    let mut request = agent.get(url);
    if have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let mut response = request.call().map_err(|e| format!("offline: {e}"))?;
    let status = response.status().as_u16();
    let length = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    let mut done = match status {
        206 => have,
        200 => 0,
        416 => {
            // The part file is already as long as the real one, or longer.
            return finish(&part, sha256, to);
        }
        _ => return Err(format!("server answered {status}")),
    };
    let total = length.map(|l| l + done);
    if total.is_some_and(|t| t > MAX_BYTES) {
        return Err("file is larger than expected".into());
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(done > 0)
        .truncate(done == 0)
        .open(&part)
        .map_err(|e| format!("disk: {e}"))?;
    let mut body = response.body_mut().as_reader();
    let mut buf = vec![0; 1 << 17];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        let n = body.read(&mut buf).map_err(|e| format!("offline: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("disk: {e}"))?;
        done += n as u64;
        if done > MAX_BYTES {
            drop(file);
            let _ = fs::remove_file(&part);
            return Err("file is larger than expected".into());
        }
        progress(done, total);
    }
    if total.is_some_and(|t| done < t) {
        return Err("offline: connection ended early".into());
    }
    file.sync_all().map_err(|e| format!("disk: {e}"))?;
    drop(file);
    finish(&part, sha256, to)
}

fn finish(part: &Path, sha256: &str, to: &Path) -> Result<(), String> {
    if fingerprint(part).map_err(|e| format!("disk: {e}"))? != sha256 {
        let _ = fs::remove_file(part);
        return Err("fingerprint does not match".into());
    }
    fs::rename(part, to).map_err(|e| format!("disk: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const BODY: &[u8] = b"pretend this is a language model";

    /// A tiny web server. Returns its address and the Range headers it saw.
    fn serve(body: &'static [u8], times: usize) -> (String, Arc<Mutex<Vec<String>>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/m", server.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        std::thread::spawn(move || {
            for _ in 0..times {
                let (mut conn, _) = server.accept().unwrap();
                let mut range = String::new();
                for line in BufReader::new(conn.try_clone().unwrap()).lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(r) = line.to_lowercase().strip_prefix("range: bytes=") {
                        range = r.into();
                    }
                }
                let from: usize = range.trim_end_matches('-').parse().unwrap_or(0);
                let status = match from {
                    0 => "200 OK",
                    n if n >= body.len() => "416 Range Not Satisfiable",
                    _ => "206 Partial Content",
                };
                let rest = body.get(from..).unwrap_or(b"");
                log.lock().unwrap().push(range);
                write!(
                    conn,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    rest.len()
                )
                .unwrap();
                conn.write_all(rest).unwrap();
            }
        });
        (url, seen)
    }

    fn sha(b: &[u8]) -> String {
        hex(&Sha256::digest(b))
    }

    #[test]
    fn keeps_a_file_with_the_right_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("m.gguf");
        let (url, _) = serve(BODY, 1);
        let mut last = (0, None);
        fetch(&url, &sha(BODY), &to, &AtomicBool::new(false), |a, b| {
            last = (a, b)
        })
        .unwrap();
        assert_eq!(fs::read(&to).unwrap(), BODY);
        assert_eq!(last, (BODY.len() as u64, Some(BODY.len() as u64)));
        assert!(!to.with_extension("part").exists());
    }

    #[test]
    fn refuses_a_file_that_was_altered() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("m.gguf");
        let (url, _) = serve(BODY, 1);
        let r = fetch(
            &url,
            &sha(b"other"),
            &to,
            &AtomicBool::new(false),
            |_, _| {},
        );
        assert_eq!(r.unwrap_err(), "fingerprint does not match");
        assert!(!to.exists() && !to.with_extension("part").exists());
    }

    #[test]
    fn carries_on_after_a_stop() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("m.gguf");
        fs::write(to.with_extension("part"), &BODY[..10]).unwrap();
        let (url, seen) = serve(BODY, 2);
        let r = fetch(&url, &sha(BODY), &to, &AtomicBool::new(true), |_, _| {});
        assert_eq!(r.unwrap_err(), "stopped");
        fetch(&url, &sha(BODY), &to, &AtomicBool::new(false), |_, _| {}).unwrap();
        assert_eq!(fs::read(&to).unwrap(), BODY);
        assert_eq!(*seen.lock().unwrap(), ["10-", "10-"]);
    }

    #[test]
    fn a_complete_part_file_is_checked_and_used() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("m.gguf");
        fs::write(to.with_extension("part"), BODY).unwrap();
        let (url, _) = serve(BODY, 1);
        fetch(&url, &sha(BODY), &to, &AtomicBool::new(false), |_, _| {}).unwrap();
        assert!(to.exists());
    }

    #[test]
    fn the_real_address_is_pinned_and_encrypted() {
        assert!(MODEL_URL.starts_with("https://") && !MODEL_URL.contains("/main/"));
        assert_eq!(MODEL_SHA256.len(), 64);
    }
}
