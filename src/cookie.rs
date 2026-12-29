//! The uztracker.me login cookie (`bb_data`): pulling it out of whatever the user
//! pastes, and keeping it in the per-user data directory (never in the repository).

use std::path::{Path, PathBuf};

use crate::net;
use crate::source::Source;

const COOKIE_NAME: &str = "bb_data";
const COOKIE_FILE: &str = "uztracker-cookie.txt";
const MAX_VALUE_LEN: usize = 2048;

/// Safe to put in a `Cookie` header: visible ASCII, no `;`, no spaces, bounded length.
pub fn is_valid_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_VALUE_LEN
        && value.chars().all(|c| c.is_ascii_graphic() && c != ';')
}

fn valid(value: &str) -> Option<String> {
    is_valid_value(value).then(|| value.to_owned())
}

fn from_json(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Array(items) => items.iter().find_map(from_json),
        serde_json::Value::Object(map) => {
            if map.get("name").and_then(|name| name.as_str()) == Some(COOKIE_NAME) {
                map.get("value").and_then(|value| value.as_str()).and_then(valid)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Accepts the JSON array exported by cookie extensions, a `bb_data=...` pair, a
/// `Cookie:` header with several cookies, or the bare value.
pub fn extract_bb_data(input: &str) -> Option<String> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(text) {
        if let Some(value) = from_json(&json) {
            return Some(value);
        }
        // A cookie export without bb_data, or a different single cookie: not usable.
        if json.is_array() || json.get("name").is_some() {
            return None;
        }
    }
    let text = text.strip_prefix("Cookie:").map(str::trim).unwrap_or(text);
    let prefix = format!("{COOKIE_NAME}=");
    if let Some(value) = text
        .split(';')
        .map(str::trim)
        .find_map(|part| part.strip_prefix(prefix.as_str()))
    {
        return valid(value.trim());
    }
    if text.contains('=') || text.contains(';') {
        return None;
    }
    valid(text)
}

fn cookie_file(dir: &Path) -> PathBuf {
    dir.join(COOKIE_FILE)
}

pub fn save_cookie_to(dir: &Path, value: &str) -> Result<(), String> {
    if !is_valid_value(value) {
        return Err("The cookie value is not valid.".to_owned());
    }
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("Could not create {}: {error}", dir.display()))?;
    let path = cookie_file(dir);
    crate::net::write_atomic(&path, value)
        .map_err(|error| format!("Could not save the cookie file: {error}"))
}

pub fn load_cookie_from(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(cookie_file(dir)).ok()?;
    valid(text.trim())
}

/// The saved cookie, but only for a source that needs one: the cookie must never be
/// sent to any other site (rutracker.ru is plain HTTP).
pub fn cookie_for_from(dir: &Path, source: Source) -> Option<String> {
    if source.needs_cookie() {
        load_cookie_from(dir)
    } else {
        None
    }
}

/// Invalid R2 data is a configuration error. Only a valid but expired
/// cookie should trigger the manual login prompt and retry cooldown.
fn active_default(data: &str, now: u64) -> Result<Option<String>, net::FetchError> {
    let invalid = || net::FetchError::Failed("Invalid shared login file on R2.".into());
    let json: serde_json::Value = serde_json::from_str(data).map_err(|_| invalid())?;
    let expires = json.get("expirationDate").and_then(|v| v.as_f64()).ok_or_else(invalid)?;
    let value = from_json(&json).ok_or_else(invalid)?;
    Ok((expires > now as f64).then_some(value))
}

const URL: &str = "https://pub-c4294b11a2c74ba5ad8c691de0f8bb33.r2.dev/cookie.json";
const CACHE: &str = "uztracker-shared.json";

fn download() -> Result<String, net::FetchError> {
    use std::io::Read;
    let failed = |_| net::FetchError::Failed("Cannot download shared login from R2.".into());
    let response = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build().map_err(failed)?
        .get(URL).send().map_err(failed)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(net::FetchError::Failed(format!("R2 HTTP {}", response.status())));
    }
    let mut data = String::new();
    response.take(8193).read_to_string(&mut data)
        .map_err(|_| net::FetchError::Failed("Cannot read R2 response.".into()))?;
    if data.len() > 8192 {
        return Err(net::FetchError::Failed("Unexpected R2 response size.".into()));
    }
    Ok(data)
}

pub fn with_login<T>(
    source: Source,
    mut fetch: impl FnMut(Option<&str>) -> Result<T, net::FetchError>,
) -> Result<T, net::FetchError> {
    if !source.needs_cookie() {
        return fetch(None);
    }
    let dir = net::data_dir().ok_or_else(|| net::FetchError::Failed("No local data directory.".into()))?;
    if let Some(personal) = cookie_for_from(&dir, source) {
        return fetch(Some(&personal));
    }
    shared(&dir, download, |value| fetch(Some(value)))
}

fn shared<T>(
    dir: &Path,
    download: impl FnOnce() -> Result<String, net::FetchError>,
    fetch: impl FnMut(&str) -> Result<T, net::FetchError>,
) -> Result<T, net::FetchError> {
    shared_at(dir, net::now_secs(), download, fetch)
}

fn shared_at<T>(
    dir: &Path,
    now: u64,
    download: impl FnOnce() -> Result<String, net::FetchError>,
    mut fetch: impl FnMut(&str) -> Result<T, net::FetchError>,
) -> Result<T, net::FetchError> {
    use net::FetchError::{AuthExpired, Failed};
    let path = dir.join(CACHE);
    let cached = std::fs::read_to_string(&path).ok().and_then(|s| active_default(&s, now).ok().flatten());
    if let Some(value) = &cached {
        match fetch(value) {
            Err(AuthExpired) => (),
            result => return result,
        }
    }
    let retry = dir.join("uztracker-retry");
    if std::fs::read_to_string(&retry).ok().and_then(|s| s.parse::<u64>().ok())
        .is_some_and(|t| now.saturating_sub(t) < 900 && t <= now) {
        return Err(AuthExpired);
    }
    let io_error = |e| Failed(format!("Cannot cache shared login: {e}"));
    std::fs::create_dir_all(dir).map_err(io_error)?;
    let data = download()?;
    let Some(value) = active_default(&data, now)?.filter(|v| cached.as_ref() != Some(v)) else {
        net::write_atomic(&retry, &now.to_string()).map_err(io_error)?;
        return Err(AuthExpired);
    };
    net::write_atomic(&path, &data).map_err(io_error)?;
    let result = fetch(&value);
    if matches!(&result, Err(AuthExpired)) {
        net::write_atomic(&retry, &now.to_string()).map_err(io_error)?;
    }
    result
}

pub fn reset_cookie() -> Result<(), String> {
    let dir = net::data_dir().ok_or("No per-user data directory is available.")?;
    match std::fs::remove_file(cookie_file(&dir)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn save_cookie(value: &str) -> Result<(), String> {
    let dir = net::data_dir().ok_or("No per-user data directory is available.")?;
    save_cookie_to(&dir, value)
}

pub fn load_cookie() -> Option<String> {
    load_cookie_from(&net::data_dir()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // Fake value with the same shape as a real bb_data cookie (percent-encoded JSON).
    const VALUE: &str = "%7B%22uk%22%3A%22TESTKEY%22%2C%22uid%22%3A1%2C%22sid%22%3A%22TESTSID%22%7D";

    #[test]
    fn extracts_from_a_cookie_extension_json_export() {
        let json = format!(
            r#"[
    {{
        "domain": "uztracker.me",
        "expirationDate": 1812027838.376775,
        "hostOnly": true,
        "httpOnly": true,
        "name": "bb_data",
        "path": "/",
        "sameSite": "lax",
        "secure": true,
        "session": false,
        "storeId": null,
        "value": "{VALUE}"
    }}
]"#
        );
        assert_eq!(extract_bb_data(&json).as_deref(), Some(VALUE));
    }

    #[test]
    fn extracts_from_a_single_json_object() {
        let json = format!(r#"{{"name":"bb_data","value":"{VALUE}"}}"#);
        assert_eq!(extract_bb_data(&json).as_deref(), Some(VALUE));
    }

    #[test]
    fn json_without_bb_data_is_rejected() {
        assert_eq!(extract_bb_data(r#"[{"name":"other","value":"abc"}]"#), None);
        assert_eq!(extract_bb_data(r#"{"name":"other","value":"abc"}"#), None);
        assert_eq!(extract_bb_data("[]"), None);
    }

    #[test]
    fn extracts_from_a_name_value_pair() {
        assert_eq!(extract_bb_data(&format!("bb_data={VALUE}")).as_deref(), Some(VALUE));
    }

    #[test]
    fn extracts_from_a_cookie_header_with_other_cookies() {
        let header = format!("Cookie: a=1; bb_data={VALUE}; b=2");
        assert_eq!(extract_bb_data(&header).as_deref(), Some(VALUE));
    }

    #[test]
    fn extracts_a_bare_value_even_with_surrounding_whitespace() {
        assert_eq!(extract_bb_data(VALUE).as_deref(), Some(VALUE));
        assert_eq!(extract_bb_data(&format!("  {VALUE}\r\n")).as_deref(), Some(VALUE));
    }

    #[test]
    fn accepts_the_decoded_json_value_pasted_bare() {
        let decoded = r#"{"uk":"K","uid":1,"sid":"S"}"#;
        assert_eq!(extract_bb_data(decoded).as_deref(), Some(decoded));
    }

    #[test]
    fn rejects_empty_and_unusable_input() {
        for input in ["", "   ", "bb_data=", "bb_data=a\nb", "some other text", "foo=bar"] {
            assert_eq!(extract_bb_data(input), None, "input {input:?}");
        }
    }

    #[test]
    fn value_validation() {
        assert!(is_valid_value(VALUE));
        assert!(!is_valid_value(""));
        assert!(!is_valid_value("a;b"));
        assert!(!is_valid_value("a b"));
        assert!(!is_valid_value("a\r\nb"));
        assert!(!is_valid_value("caf\u{e9}"));
        assert!(!is_valid_value(&"x".repeat(2049)));
        assert!(is_valid_value(&"x".repeat(2048)));
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("m0nkrus-cookie-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = temp_dir("roundtrip");
        save_cookie_to(&dir, VALUE).expect("save");
        assert_eq!(load_cookie_from(&dir).as_deref(), Some(VALUE));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_without_a_file_is_none() {
        let dir = temp_dir("missing");
        assert_eq!(load_cookie_from(&dir), None);
    }

    #[test]
    fn save_rejects_an_invalid_value_and_writes_nothing() {
        let dir = temp_dir("invalid");
        assert!(save_cookie_to(&dir, "a;b").is_err());
        assert!(!dir.join("uztracker-cookie.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_ignores_a_tampered_file() {
        let dir = temp_dir("tampered");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("uztracker-cookie.txt"), "a b\nc").unwrap();
        assert_eq!(load_cookie_from(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_expires_at_deadline() {
        let data = r#"{"name":"bb_data","value":"test","expirationDate":100}"#;
        assert_eq!(active_default(data, 99).unwrap().as_deref(), Some("test"));
        assert!(active_default(data, 100).unwrap().is_none());
        assert!(active_default("", 0).is_err());
        assert!(with_login(Source::RuTracker, |v| Ok(v.is_none())).unwrap());
    }

    #[test]
    fn shared_refreshes_only_after_login_rejection() {
        use net::FetchError::*;
        let dir = temp_dir("shared");
        let json = |v| format!(r#"{{"name":"bb_data","value":"{v}","expirationDate":4102444800}}"#);
        assert_eq!(shared(&dir, || Ok(json("first")), |v| Ok(v.to_owned())), Ok("first".into()));
        assert_eq!(shared(&dir, || panic!(), |_| Ok(1)), Ok(1));
        assert_eq!(shared(&dir, || panic!(), |_| Err::<(), _>(Failed("offline".into()))), Err(Failed("offline".into())));
        assert_eq!(shared(&dir, || Ok(json("next")), |v| if v == "first" { Err(AuthExpired) } else { Ok(v.to_owned()) }), Ok("next".into()));
        assert_eq!(shared(&dir, || Ok(json("next")), |_| Err::<(), _>(AuthExpired)), Err(AuthExpired));
        assert_eq!(shared(&dir, || panic!(), |_| Err::<(), _>(AuthExpired)), Err(AuthExpired));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_sources_that_need_a_cookie_ever_get_one() {
        let dir = temp_dir("cookie-for");
        save_cookie_to(&dir, VALUE).expect("save");
        assert_eq!(cookie_for_from(&dir, Source::UzTracker).as_deref(), Some(VALUE));
        assert_eq!(cookie_for_from(&dir, Source::RuTracker), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_source_that_needs_a_cookie_gets_none_when_nothing_is_saved() {
        let dir = temp_dir("cookie-for-empty");
        assert_eq!(cookie_for_from(&dir, Source::UzTracker), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn malformed_shared_login_is_not_a_login_rejection() {
        let dir = temp_dir("malformed");
        for input in ["{", "{}", r#"{"name":"bb_data","expirationDate":4102444800}"#] {
            let result = shared(&dir, || Ok(input.into()), |_| Ok(()));
            assert!(matches!(result, Err(net::FetchError::Failed(_))));
            assert!(!dir.join("uztracker-retry").exists());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn retry_resumes_at_exactly_fifteen_minutes() {
        let dir = temp_dir("retry-boundary");
        let expired = r#"{"name":"bb_data","value":"old","expirationDate":99}"#;
        let fresh = r#"{"name":"bb_data","value":"new","expirationDate":2000}"#;
        let auth = Err(net::FetchError::AuthExpired);
        assert_eq!(shared_at(&dir, 100, || Ok(expired.into()), |_| Ok(())), auth);
        assert_eq!(shared_at(&dir, 999, || panic!(), |_| Ok(())), auth);
        assert_eq!(shared_at(&dir, 1000, || Ok(fresh.into()), |v| Ok(v.to_owned())), Ok("new".into()));
        let _ = std::fs::remove_dir_all(dir);
    }

}
