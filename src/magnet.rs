//! Opening magnet links through the operating system's `magnet:` handler
//! (e.g. qBittorrent), NOT through the default web browser.
//!
//! egui's `Hyperlink` ends up in `webbrowser::open`, which on Windows ignores the URL
//! scheme: it looks up the default *http* browser and launches it with the link as an
//! argument, bypassing the user's `magnet:` association.

/// Bytes a genuine TorrentPier magnet link consists of: everything else is
/// percent-encoded, so quotes, spaces, backslashes and non-ASCII never appear.
fn is_safe_magnet_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'-' | b'.' | b'_' | b'~' | b':' | b'/' | b'?' | b'=' | b'&' | b'%' | b'+'
        )
}

/// Only genuine magnet URIs made of safe bytes may be handed to the shell, so a link
/// cannot add arguments to the torrent client's command line (`"%1"` quoting).
pub fn is_openable_magnet(url: &str) -> bool {
    const PREFIX: &str = "magnet:?";
    url.len() > PREFIX.len()
        && url.get(..PREFIX.len()).is_some_and(|head| head.eq_ignore_ascii_case(PREFIX))
        && url.bytes().all(is_safe_magnet_byte)
}

/// Opens `url` with the handler registered for the `magnet:` scheme.
pub fn open_magnet(url: &str) -> Result<(), String> {
    if !is_openable_magnet(url) {
        return Err("Refusing to open: not a valid magnet link.".to_owned());
    }
    // `open` uses ShellExecute on Windows, so the user's `magnet:` association decides.
    open::that_detached(url).map_err(|error| format!("Could not open magnet link: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_real_magnet_links() {
        assert!(is_openable_magnet("magnet:?xt=urn:btih:ABCDEF0123456789&dn=Adobe+Photoshop+2025"));
        assert!(is_openable_magnet(
            "magnet:?xt=urn:btih:ABC&dn=A%20B&tr=http%3A%2F%2Fbt.t-ru.org%2Fann%3Fmagnet"
        ));
        assert!(is_openable_magnet("MAGNET:?xt=urn:btih:ABC"));
    }

    #[test]
    fn rejects_other_schemes_and_empty() {
        assert!(!is_openable_magnet(""));
        assert!(!is_openable_magnet("https://rutracker.ru/"));
        assert!(!is_openable_magnet("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_openable_magnet("javascript:alert(1)"));
        assert!(!is_openable_magnet("magnet:"));
        assert!(!is_openable_magnet("magnet:xt=urn:btih:ABC")); // missing '?'
        assert!(!is_openable_magnet(" magnet:?xt=urn:btih:ABC"));
    }

    #[test]
    fn rejects_control_characters() {
        assert!(!is_openable_magnet("magnet:?xt=urn:btih:ABC\n&dn=x"));
        assert!(!is_openable_magnet("magnet:?xt=urn:btih:ABC\r\ncalc.exe"));
        assert!(!is_openable_magnet("magnet:?xt=urn:btih:ABC\0"));
    }

    #[test]
    fn rejects_characters_that_could_break_out_of_the_handler_command_line() {
        for url in [
            r#"magnet:?xt=urn:btih:ABC" --flag"#,
            "magnet:?xt=urn:btih:ABC --flag",
            r"magnet:?xt=urn:btih:ABC\..\x",
            "magnet:?xt=urn:btih:ABC'x",
            "magnet:?xt=urn:btih:ABC`x",
            "magnet:?xt=urn:btih:ABC<x>",
            "magnet:?xt=urn:btih:ABC|x",
            "magnet:?xt=urn:btih:ABC^x",
            "magnet:?xt=urn:btih:ABC\u{e9}",
        ] {
            assert!(!is_openable_magnet(url), "{url}");
        }
    }

    #[test]
    fn accepts_an_uppercase_scheme() {
        assert!(is_openable_magnet("MAGNET:?xt=urn:btih:ABC"));
    }

    #[test]
    fn accepts_a_percent_encoded_tracker_magnet() {
        assert!(is_openable_magnet(
            "magnet:?xt=urn:btih:2adb2170863b33859fb449cce2b48c293b59f79b&xl=6093313775&tr=https%3A%2F%2Fuztracker.me%2Fbt%2Fannounce.php%3Fuk%3DTESTKEY&dn=Adobe+Photoshop+2026+%28v27.11.1%29+Multilingual"
        ));
    }

    #[test]
    fn open_magnet_refuses_invalid_links_without_launching_anything() {
        assert!(open_magnet("https://example.com").is_err());
        assert!(open_magnet("").is_err());
    }
}
