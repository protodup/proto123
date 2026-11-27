//! Native HTTP worker for `Fetch` (contracts/host-io.md §2, research R23, FR-040). One `GET` per
//! worker thread, with a 30-second limit, at most 10 redirects, and a body read limit of
//! `max_bytes + 1`. Failures become typed `IoError` codes, so no URL or library text reaches the
//! core or the status bar.

use proto123_engine::IoError;
use std::sync::mpsc::Sender;
use std::time::Duration;

/// The limit on one request, from the first byte to the last (research R23).
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// Redirects followed before the request fails (contracts/host-io.md §2).
pub const MAX_REDIRECTS: u32 = 10;

/// The result of one worker, sent back to the loop with its token.
pub struct Done {
    pub token: u64,
    pub url: String,
    pub result: Result<Vec<u8>, IoError>,
}

/// Installs the `ring` TLS provider once, before any request (research R2). A second install is
/// harmless: the first one stays.
pub fn install_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Starts a worker that fetches `url` and sends its result on `done`.
pub fn spawn(token: u64, url: String, max_bytes: u64, timeout: Duration, done: Sender<Done>) {
    std::thread::spawn(move || {
        let result = fetch(&url, max_bytes, timeout);
        // The loop may have gone away; a result nobody waits for is dropped.
        let _ = done.send(Done { token, url, result });
    });
}

/// Fetches `url` with a `GET`. A non-2xx answer is `Http { status }`; a body over `max_bytes` is
/// `TooLarge`, read no further than `max_bytes + 1`.
pub fn fetch(url: &str, max_bytes: u64, timeout: Duration) -> Result<Vec<u8>, IoError> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .max_redirects(MAX_REDIRECTS)
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut response = agent.get(url).call().map_err(map_error)?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(IoError::Http { status });
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(max_bytes.saturating_add(1))
        .read_to_vec()
        .map_err(map_error)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(IoError::TooLarge);
    }
    Ok(bytes)
}

/// Maps a transport error to a typed code. The library's own text is never kept.
fn map_error(error: ureq::Error) -> IoError {
    match error {
        ureq::Error::Timeout(_) | ureq::Error::BodyStalled => IoError::Timeout,
        ureq::Error::BodyExceedsLimit(_) => IoError::TooLarge,
        _ => IoError::Network,
    }
}
