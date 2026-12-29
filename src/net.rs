//! Resilient access to rutracker.ru (plain HTTP, domain fixed):
//! retry/backoff, DNS-over-HTTPS fallback and an on-disk cache of the last good result.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::blocking::Client;

use crate::source::Source;
use crate::model::{AppVendor, OnlineFoundApp};

const CACHE_HEADER: &str = "v1";

pub enum Attempt<E> {
    /// Worth retrying (timeouts, connection errors, 5xx, 429).
    Transient(E),
    /// Retrying will not help (4xx, malformed request).
    Permanent(E),
}

/// Runs `op`, retrying transient failures up to `max_retries` times.
/// Waits `base_delay * 2^n` between attempts via `sleep`.
pub fn retry_with_backoff<T, E>(
    max_retries: u32,
    base_delay: Duration,
    mut sleep: impl FnMut(Duration),
    mut op: impl FnMut() -> Result<T, Attempt<E>>,
) -> Result<T, E> {
    let mut attempt = 0u32;
    loop {
        match op() {
            Ok(value) => return Ok(value),
            Err(Attempt::Permanent(error)) => return Err(error),
            Err(Attempt::Transient(error)) => {
                if attempt >= max_retries {
                    return Err(error);
                }
                sleep(base_delay.saturating_mul(1u32 << attempt.min(16)));
                attempt += 1;
            }
        }
    }
}

pub fn is_transient_status(status: u16) -> bool {
    matches!(status, 408 | 429 | 500..=599)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// Anything that is not a login problem; the text is shown to the user.
    Failed(String),
    /// The login is missing, expired or rejected.
    AuthExpired,
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Failed(message) => f.write_str(message),
            FetchError::AuthExpired => f.write_str("The login cookie is missing or expired."),
        }
    }
}

/// A verification challenge alone does not mean the login expired.
pub fn is_auth_wall(status: u16, final_path: &str, body: &str) -> bool {
    !is_challenge(status, body) && (final_path.starts_with("/login") || status == 401)
}

fn is_challenge(status: u16, body: &str) -> bool {
    matches!(status, 401 | 403 | 503)
        && (body.contains("Just a moment") || body.contains("/cdn-cgi/challenge-platform"))
}

fn classify_reqwest_error(error: reqwest::Error) -> Attempt<FetchError> {
    let failure = FetchError::Failed(error.to_string());
    if error.is_builder() || error.is_redirect() {
        Attempt::Permanent(failure)
    } else {
        Attempt::Transient(failure)
    }
}

const MAX_TRACKER_BYTES: u64 = 5 * 1024 * 1024;
const MAX_DOH_BYTES: u64 = 64 * 1024;

fn limited_text(reader: impl std::io::Read, limit: u64) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind, Read};
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(Error::new(ErrorKind::InvalidData, "Response exceeds size limit"));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// GET `url` as text, retrying transient failures (`max_retries` extra attempts).
///
/// Only a rejected login triggers cookie refresh. Challenges are reported separately.
pub fn fetch_text(
    client: &Client,
    url: &str,
    cookie: Option<&str>,
    max_retries: u32,
    base_delay: Duration,
) -> Result<String, FetchError> {
    retry_with_backoff(max_retries, base_delay, std::thread::sleep, || {
        let mut request = client.get(url);
        if let Some(cookie) = cookie {
            let mut value = reqwest::header::HeaderValue::from_str(&format!("bb_data={cookie}"))
                .map_err(|_| {
                    Attempt::Permanent(FetchError::Failed(
                        "The saved cookie contains invalid characters.".to_owned(),
                    ))
                })?;
            value.set_sensitive(true);
            request = request.header(reqwest::header::COOKIE, value);
        }
        let response = request.send().map_err(classify_reqwest_error)?;
        let status = response.status();
        let final_path = response.url().path().to_owned();
        let body = limited_text(response, MAX_TRACKER_BYTES).map_err(|error| {
            let failure = FetchError::Failed(error.to_string());
            if error.kind() == std::io::ErrorKind::InvalidData {
                Attempt::Permanent(failure)
            } else {
                Attempt::Transient(failure)
            }
        })?;

        if cookie.is_some() && is_challenge(status.as_u16(), &body) {
            return Err(Attempt::Permanent(FetchError::Failed(
                "Cloudflare verification required. Cookie validity is unknown. Retry later.".into(),
            )));
        }
        if cookie.is_some() && is_auth_wall(status.as_u16(), &final_path, &body) {
            return Err(Attempt::Permanent(FetchError::AuthExpired));
        }
        if !status.is_success() {
            let failure = FetchError::Failed(format!("HTTP {status}"));
            return Err(if is_transient_status(status.as_u16()) {
                Attempt::Transient(failure)
            } else {
                Attempt::Permanent(failure)
            });
        }
        Ok(body)
    })
}

/// Extracts IPv4/IPv6 address records from a DoH JSON answer (Cloudflare / Google format).
pub fn parse_doh_answer(json: &str) -> Vec<IpAddr> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    value
        .get("Answer")
        .and_then(|answer| answer.as_array())
        .map(|records| {
            records
                .iter()
                .filter(|record| matches!(record.get("type").and_then(|t| t.as_u64()), Some(1 | 28)))
                .filter_map(|record| record.get("data")?.as_str()?.parse::<IpAddr>().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Resolves `host` through DNS-over-HTTPS (Cloudflare, then Google), bypassing the
/// system resolver so ISP DNS poisoning does not apply.
pub fn resolve_via_doh(host: &str) -> Result<Vec<IpAddr>, String> {
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|error| format!("Failed creating DoH client: {error}"))?;

    let endpoints = [
        format!("https://1.1.1.1/dns-query?name={host}&type=A"),
        format!("https://8.8.8.8/resolve?name={host}&type=A"),
    ];
    let mut last_error = String::from("no DoH endpoint tried");
    for url in endpoints {
        match client
            .get(&url)
            .header("accept", "application/dns-json")
            .send()
            .and_then(|response| response.error_for_status())
            .map_err(|error| error.to_string())
            .and_then(|response| limited_text(response, MAX_DOH_BYTES).map_err(|e| e.to_string()))
        {
            Ok(body) => {
                let addresses = parse_doh_answer(&body);
                if !addresses.is_empty() {
                    return Ok(addresses);
                }
                last_error = format!("{url}: no address records");
            }
            Err(error) => last_error = format!("{url}: {error}"),
        }
    }
    Err(last_error)
}

fn sanitize(field: &str) -> String {
    field.replace(['\t', '\n', '\r'], " ")
}

fn vendor_to_str(vendor: AppVendor) -> &'static str {
    match vendor {
        AppVendor::Adobe => "adobe",
        AppVendor::Autodesk => "autodesk",
    }
}

fn vendor_from_str(text: &str) -> Option<AppVendor> {
    match text {
        "adobe" => Some(AppVendor::Adobe),
        "autodesk" => Some(AppVendor::Autodesk),
        _ => None,
    }
}

/// Text format: header `v1<TAB>saved_at`, then one `vendor<TAB>posted_at<TAB>version<TAB>name<TAB>magnet` per app.
pub fn serialize_cache(apps: &[OnlineFoundApp], saved_at: u64) -> String {
    let mut text = format!("{CACHE_HEADER}\t{saved_at}\n");
    for app in apps {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            vendor_to_str(app.vendor),
            app.posted_at,
            sanitize(&app.version),
            sanitize(&app.name),
            sanitize(&app.magnet),
        ));
    }
    text
}

pub fn parse_cache(text: &str) -> Option<(u64, Vec<OnlineFoundApp>)> {
    let mut lines = text.lines();
    let mut header = lines.next()?.split('\t');
    if header.next()? != CACHE_HEADER {
        return None;
    }
    let saved_at = header.next()?.parse::<u64>().ok()?;

    let apps: Vec<OnlineFoundApp> = lines
        .filter_map(|line| {
            let mut fields = line.splitn(5, '\t');
            let vendor = vendor_from_str(fields.next()?)?;
            let posted_at = fields.next()?.parse::<u64>().ok()?;
            let version = fields.next()?.to_owned();
            let name = fields.next()?.to_owned();
            let magnet = fields.next()?.to_owned();
            Some(OnlineFoundApp { vendor, version, name, magnet, posted_at })
        })
        .collect();

    if apps.is_empty() { None } else { Some((saved_at, apps)) }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.is_empty())
}

pub fn data_dir_from_env(
    local_app_data: Option<&str>,
    xdg_cache_home: Option<&str>,
    home: Option<&str>,
) -> Option<PathBuf> {
    if let Some(dir) = non_empty(local_app_data) {
        return Some(PathBuf::from(dir).join("M0nkrus Tracker"));
    }
    if let Some(dir) = non_empty(xdg_cache_home) {
        return Some(PathBuf::from(dir).join("m0nkrus-tracker"));
    }
    non_empty(home).map(|dir| PathBuf::from(dir).join(".cache").join("m0nkrus-tracker"))
}

/// Per-user directory holding the online cache files and the saved cookie.
pub fn data_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var(name).ok();
    data_dir_from_env(
        var("LOCALAPPDATA").as_deref(),
        var("XDG_CACHE_HOME").as_deref(),
        var("HOME").as_deref(),
    )
}

fn cache_path(source: Source) -> Option<PathBuf> {
    data_dir().map(|dir| dir.join(source.cache_file()))
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `contents` to a unique temp file next to `path`, then renames it over `path`.
/// The rename is atomic, so readers never see a partial file. The directory must exist.
pub fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    let file_name = path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    let tmp = path.with_file_name(format!(
        "{file_name}.{}.{}.tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = std::fs::write(&tmp, contents).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Best-effort: failures to write the cache never affect the caller.
pub fn save_cache(source: Source, apps: &[OnlineFoundApp]) {
    let Some(path) = cache_path(source) else { return };
    if let Some(dir) = path.parent()
        && std::fs::create_dir_all(dir).is_err() {
            return;
        }
    let _ = write_atomic(&path, &serialize_cache(apps, now_secs()));
}

/// Returns the cached apps and how many seconds old they are.
pub fn load_cache(source: Source) -> Option<(u64, Vec<OnlineFoundApp>)> {
    let text = std::fs::read_to_string(cache_path(source)?).ok()?;
    let (saved_at, apps) = parse_cache(&text)?;
    Some((now_secs().saturating_sub(saved_at), apps))
}

/// Human-friendly age of cached data, e.g. "just now", "5 min ago", "3 h ago", "2 days ago".
pub fn format_age(seconds: u64) -> String {
    match seconds {
        0..=59 => "just now".to_owned(),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86_399 => format!("{} h ago", seconds / 3600),
        86_400..=172_799 => "1 day ago".to_owned(),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppVendor;
    use std::cell::{Cell, RefCell};

    fn run(
        max_retries: u32,
        outcomes: Vec<Result<&'static str, Attempt<&'static str>>>,
    ) -> (Result<&'static str, &'static str>, usize, Vec<Duration>) {
        let calls = Cell::new(0usize);
        let sleeps = RefCell::new(Vec::new());
        let outcomes = RefCell::new(outcomes.into_iter());
        let result = retry_with_backoff(
            max_retries,
            Duration::from_millis(500),
            |d| sleeps.borrow_mut().push(d),
            || {
                calls.set(calls.get() + 1);
                outcomes.borrow_mut().next().expect("op called too often")
            },
        );
        (result, calls.get(), sleeps.into_inner())
    }

    #[test]
    fn retry_returns_first_success_without_sleeping() {
        let (result, calls, sleeps) = run(2, vec![Ok("page")]);
        assert_eq!(result, Ok("page"));
        assert_eq!(calls, 1);
        assert!(sleeps.is_empty());
    }

    #[test]
    fn retry_recovers_after_transient_error() {
        let (result, calls, sleeps) = run(2, vec![Err(Attempt::Transient("timeout")), Ok("page")]);
        assert_eq!(result, Ok("page"));
        assert_eq!(calls, 2);
        assert_eq!(sleeps, vec![Duration::from_millis(500)]);
    }

    #[test]
    fn retry_gives_up_after_max_retries_with_exponential_backoff() {
        let (result, calls, sleeps) = run(
            2,
            vec![
                Err(Attempt::Transient("t1")),
                Err(Attempt::Transient("t2")),
                Err(Attempt::Transient("t3")),
            ],
        );
        assert_eq!(result, Err("t3"));
        assert_eq!(calls, 3);
        assert_eq!(sleeps, vec![Duration::from_millis(500), Duration::from_millis(1000)]);
    }

    #[test]
    fn retry_stops_immediately_on_permanent_error() {
        let (result, calls, sleeps) = run(2, vec![Err(Attempt::Permanent("404"))]);
        assert_eq!(result, Err("404"));
        assert_eq!(calls, 1);
        assert!(sleeps.is_empty());
    }

    #[test]
    fn retry_with_zero_retries_tries_once() {
        let (result, calls, _) = run(0, vec![Err(Attempt::Transient("t1"))]);
        assert_eq!(result, Err("t1"));
        assert_eq!(calls, 1);
    }

    #[test]
    fn transient_statuses() {
        for status in [408, 429, 500, 502, 503, 504] {
            assert!(is_transient_status(status), "{status} should be transient");
        }
        for status in [200, 301, 400, 403, 404] {
            assert!(!is_transient_status(status), "{status} should be permanent");
        }
    }

    #[test]
    fn parses_cloudflare_doh_answer() {
        let json = r#"{"Status":0,"TC":false,"RD":true,"RA":true,"AD":false,"CD":false,"Question":[{"name":"rutracker.ru","type":1}],"Answer":[{"name":"rutracker.ru","type":1,"TTL":13652,"data":"185.81.128.108"}]}"#;
        assert_eq!(parse_doh_answer(json), vec!["185.81.128.108".parse::<IpAddr>().unwrap()]);
    }

    #[test]
    fn parses_google_doh_answer_and_skips_cname_records() {
        let json = r#"{"Status":0,"Answer":[{"name":"www.example.","type":5,"TTL":60,"data":"example.com."},{"name":"example.com.","type":1,"TTL":20440,"data":"185.81.128.108"}]}"#;
        assert_eq!(parse_doh_answer(json), vec!["185.81.128.108".parse::<IpAddr>().unwrap()]);
    }

    #[test]
    fn doh_failure_or_garbage_yields_no_addresses() {
        assert!(parse_doh_answer(r#"{"Status":3,"Question":[{"name":"x","type":1}]}"#).is_empty());
        assert!(parse_doh_answer("<html>blocked</html>").is_empty());
        assert!(parse_doh_answer("").is_empty());
    }

    fn sample_apps() -> Vec<OnlineFoundApp> {
        vec![
            OnlineFoundApp {
                vendor: AppVendor::Adobe,
                version: "26.1".to_owned(),
                name: "Adobe Photoshop".to_owned(),
                magnet: "magnet:?xt=urn:btih:AAA&dn=a".to_owned(),
                posted_at: 1_700_000_000,
            },
            OnlineFoundApp {
                vendor: AppVendor::Autodesk,
                version: "2027.2".to_owned(),
                name: "Autodesk 3ds Max".to_owned(),
                magnet: "magnet:?xt=urn:btih:BBB".to_owned(),
                posted_at: 0,
            },
        ]
    }

    #[test]
    fn cache_round_trips() {
        let apps = sample_apps();
        let text = serialize_cache(&apps, 1_800_000_000);
        let (saved_at, loaded) = parse_cache(&text).expect("cache should parse");
        assert_eq!(saved_at, 1_800_000_000);
        assert_eq!(loaded.len(), 2);
        for (a, b) in apps.iter().zip(&loaded) {
            assert_eq!(a.vendor, b.vendor);
            assert_eq!((&a.name, &a.version, &a.magnet, a.posted_at), (&b.name, &b.version, &b.magnet, b.posted_at));
        }
    }

    #[test]
    fn cache_sanitizes_tabs_and_newlines_in_fields() {
        let mut apps = sample_apps();
        apps[0].name = "Adobe\tPhoto\nshop".to_owned();
        let (_, loaded) = parse_cache(&serialize_cache(&apps, 1)).expect("cache should parse");
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, "Adobe Photo shop");
    }

    #[test]
    fn corrupt_or_empty_cache_is_rejected() {
        assert!(parse_cache("").is_none());
        assert!(parse_cache("garbage").is_none());
        assert!(parse_cache("v1\tnot-a-number\n").is_none());
        // header only, no entries: nothing worth showing
        assert!(parse_cache("v1\t123\n").is_none());
        // a bad line invalidates nothing else but is skipped
        let text = format!("{}broken line\n", serialize_cache(&sample_apps(), 5));
        assert_eq!(parse_cache(&text).expect("still parses").1.len(), 2);
    }

    #[test]
    fn data_dir_prefers_local_app_data_then_xdg_then_home() {
        let win = data_dir_from_env(Some(r"C:\Users\u\AppData\Local"), Some("/x"), Some("/home/u")).unwrap();
        assert!(win.starts_with(r"C:\Users\u\AppData\Local"));
        assert!(win.ends_with("M0nkrus Tracker"));
        let xdg = data_dir_from_env(None, Some("/x"), Some("/home/u")).unwrap();
        assert!(xdg.starts_with("/x"));
        assert!(xdg.ends_with("m0nkrus-tracker"));
        let home = data_dir_from_env(None, None, Some("/home/u")).unwrap();
        assert!(home.starts_with("/home/u/.cache"));
        assert!(data_dir_from_env(None, None, None).is_none());
        assert!(data_dir_from_env(Some(""), Some(""), None).is_none());
    }

    #[test]
    fn challenge_is_distinct_from_expired_login() {
        let challenge = "<title>Just a moment...</title>";
        let script = r#"<script src="/cdn-cgi/challenge-platform/h/g/orchestrate/chl_page/v1"></script>"#;
        assert!(!is_auth_wall(403, "/login", challenge));
        assert!(!is_auth_wall(403, "/tracker", script));
        assert!(!is_auth_wall(503, "/tracker", challenge));
        assert!(!is_auth_wall(401, "/tracker", challenge));
        // Redirected to the login page with a normal 200 response.
        assert!(is_auth_wall(200, "/login", "<form>"));
    }

    #[test]
    fn ordinary_failures_are_not_auth_walls() {
        assert!(!is_auth_wall(403, "/tracker", "<html>Forbidden</html>"));
        assert!(!is_auth_wall(200, "/tracker", "<table class=\"forumline\">"));
        // A 5xx that is not one of the challenge statuses stays an ordinary failure.
        assert!(!is_auth_wall(500, "/tracker", "Just a moment"));
        assert!(!is_auth_wall(200, "/tracker", "mentions Just a moment in a post"));
    }

    #[test]
    fn fetch_error_messages() {
        assert_eq!(FetchError::Failed("HTTP 404".to_owned()).to_string(), "HTTP 404");
        assert!(FetchError::AuthExpired.to_string().contains("cookie"));
    }

    #[test]
    fn formats_age() {
        assert_eq!(format_age(5), "just now");
        assert_eq!(format_age(120), "2 min ago");
        assert_eq!(format_age(3 * 3600 + 10), "3 h ago");
        assert_eq!(format_age(2 * 86_400 + 5), "2 days ago");
        assert_eq!(format_age(86_400), "1 day ago");
    }

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("m0nkrus-net-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn write_atomic_replaces_existing_content_and_leaves_no_temp_file() {
        let dir = scratch_dir("replace");
        let path = dir.join("cache.tsv");
        write_atomic(&path, "old").unwrap();
        write_atomic(&path, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(file_names(&dir), vec!["cache.tsv"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_fails_and_creates_nothing_when_the_directory_is_missing() {
        let dir = scratch_dir("missing");
        assert!(write_atomic(&dir.join("no-such-dir").join("cache.tsv"), "x").is_err());
        assert!(file_names(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_writers_never_leave_a_mixed_or_partial_file() {
        let dir = scratch_dir("concurrent");
        let path = dir.join("cache.tsv");
        let writers: Vec<_> = (0..8u8)
            .map(|n| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let payload = char::from(b'a' + n).to_string().repeat(50_000);
                    for _ in 0..20 {
                        // A rename can be refused on Windows while another writer replaces
                        // the same file; that is fine, a torn file is not.
                        let _ = write_atomic(&path, &payload);
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let first = text.chars().next().unwrap();
        assert_eq!(text.len(), 50_000);
        assert!(text.chars().all(|c| c == first), "content of two writers got mixed");
        assert_eq!(file_names(&dir), vec!["cache.tsv"], "temp files were left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn body_limit_accepts_exact_size_and_rejects_overflow() {
        assert_eq!(limited_text(&b"abcd"[..], 4).unwrap(), "abcd");
        assert_eq!(limited_text(&b"abcde"[..], 4).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
    }

}
