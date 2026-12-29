//! The trackers the app can read the M0nkrus list from.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Source {
    RuTracker,
    #[default]
    UzTracker,
}

impl Source {
    pub const ALL: [Source; 2] = [Source::RuTracker, Source::UzTracker];

    /// Stable identifier used for persisted settings.
    pub fn id(self) -> &'static str {
        match self {
            Source::RuTracker => "rutracker",
            Source::UzTracker => "uztracker",
        }
    }

    pub fn from_id(id: &str) -> Option<Source> {
        Self::ALL.into_iter().find(|source| source.id() == id)
    }

    /// Name shown in the UI.
    pub fn label(self) -> &'static str {
        self.host()
    }

    pub fn host(self) -> &'static str {
        match self {
            Source::RuTracker => "rutracker.ru",
            Source::UzTracker => "uztracker.me",
        }
    }

    fn list_url(self) -> &'static str {
        match self {
            // rutracker.ru only serves plain HTTP (port 443 is refused).
            Source::RuTracker => "http://rutracker.ru/tracker.php?pid=1334502",
            // pid 1421 is the M0nkrus account (/members/m0nkrus.1421).
            Source::UzTracker => "https://uztracker.me/tracker?pid=1421",
        }
    }

    /// True when the list is fetched over HTTPS.
    pub fn is_encrypted(self) -> bool {
        self.list_url().starts_with("https://")
    }

    /// Name shown in the source picker; unencrypted sources are flagged.
    pub fn picker_label(self) -> String {
        if self.is_encrypted() {
            self.label().to_owned()
        } else {
            format!("{} (unencrypted)", self.label())
        }
    }

    /// URL of one listing page; `offset` is 0, 50, 100, ...
    pub fn page_url(self, offset: u32) -> String {
        if offset == 0 {
            self.list_url().to_owned()
        } else {
            format!("{}&start={offset}", self.list_url())
        }
    }

    /// uztracker.me answers guests with a Cloudflare challenge; a `bb_data` login cookie passes it.
    pub fn needs_cookie(self) -> bool {
        matches!(self, Source::UzTracker)
    }

    /// DNS-over-HTTPS fallback against ISP DNS poisoning (rutracker.ru only).
    pub fn uses_doh(self) -> bool {
        matches!(self, Source::RuTracker)
    }

    pub fn cache_file(self) -> &'static str {
        match self {
            Source::RuTracker => "online-cache.tsv",
            Source::UzTracker => "online-cache-uztracker.tsv",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for source in Source::ALL {
            assert_eq!(Source::from_id(source.id()), Some(source));
        }
        assert_eq!(Source::from_id("nope"), None);
        assert_eq!(Source::from_id(""), None);
    }

    #[test]
    fn default_is_uztracker() {
        assert_eq!(Source::default(), Source::UzTracker);
    }

    #[test]
    fn page_urls_follow_the_pagination_scheme() {
        assert_eq!(Source::RuTracker.page_url(0), "http://rutracker.ru/tracker.php?pid=1334502");
        assert_eq!(Source::RuTracker.page_url(50), "http://rutracker.ru/tracker.php?pid=1334502&start=50");
        assert_eq!(Source::UzTracker.page_url(0), "https://uztracker.me/tracker?pid=1421");
        assert_eq!(Source::UzTracker.page_url(100), "https://uztracker.me/tracker?pid=1421&start=100");
    }

    #[test]
    fn hosts_and_labels() {
        assert_eq!(Source::RuTracker.host(), "rutracker.ru");
        assert_eq!(Source::UzTracker.host(), "uztracker.me");
        assert_eq!(Source::RuTracker.label(), "rutracker.ru");
        assert_eq!(Source::UzTracker.label(), "uztracker.me");
    }

    #[test]
    fn only_uztracker_needs_a_cookie_and_only_rutracker_uses_doh() {
        assert!(!Source::RuTracker.needs_cookie());
        assert!(Source::UzTracker.needs_cookie());
        assert!(Source::RuTracker.uses_doh());
        assert!(!Source::UzTracker.uses_doh());
    }

    #[test]
    fn cache_files_are_distinct_and_rutracker_keeps_its_old_name() {
        assert_eq!(Source::RuTracker.cache_file(), "online-cache.tsv");
        assert_eq!(Source::UzTracker.cache_file(), "online-cache-uztracker.tsv");
    }

    #[test]
    fn only_rutracker_is_unencrypted() {
        assert!(!Source::RuTracker.is_encrypted());
        assert!(Source::UzTracker.is_encrypted());
    }

    #[test]
    fn the_picker_flags_unencrypted_sources_and_leaves_the_others_alone() {
        assert_eq!(Source::RuTracker.picker_label(), "rutracker.ru (unencrypted)");
        assert_eq!(Source::UzTracker.picker_label(), "uztracker.me");
    }
}
