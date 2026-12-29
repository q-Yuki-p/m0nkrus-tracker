//! Background loading of the online list: one worker thread per request, results
//! delivered over a channel; results of superseded requests are dropped.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use crate::model::OnlineFoundApp;
use crate::net::{self, FetchError};
use crate::source::Source;

pub type FetchResult = Result<Vec<OnlineFoundApp>, FetchError>;

pub struct LoadOutcome {
    pub source: Source,
    pub result: FetchResult,
}

struct Envelope {
    generation: u64,
    outcome: LoadOutcome,
}

pub struct OnlineLoader {
    sender: Sender<Envelope>,
    receiver: Receiver<Envelope>,
    generation: u64,
    in_flight: bool,
}

impl OnlineLoader {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver,
            generation: 0,
            in_flight: false,
        }
    }

    pub fn is_in_flight(&self) -> bool {
        self.in_flight
    }

    /// Runs `fetch` on a worker thread. Any request still running is superseded: its
    /// result will be discarded by [`poll`](Self::poll).
    pub fn start(&mut self, source: Source, fetch: impl FnOnce() -> FetchResult + Send + 'static) {
        self.generation += 1;
        self.in_flight = true;
        let generation = self.generation;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch))
                .unwrap_or_else(|_| Err(FetchError::Failed("The download thread crashed.".to_owned())));
            let _ = sender.send(Envelope {
                generation,
                outcome: LoadOutcome { source, result },
            });
        });
    }

    /// The outcome of the current request once it has finished (non-blocking).
    pub fn poll(&mut self) -> Option<LoadOutcome> {
        let mut latest = None;
        while let Ok(envelope) = self.receiver.try_recv() {
            if envelope.generation == self.generation {
                self.in_flight = false;
                latest = Some(envelope.outcome);
            }
        }
        latest
    }
}

#[derive(Debug)]
pub enum OnlineUpdate {
    /// Fresh data: replace the list.
    Fresh(Vec<OnlineFoundApp>),
    /// The fetch failed but a list is on screen: keep it and show this status line.
    KeepWithStatus(String),
    /// The fetch failed and there is nothing to show: open the error dialog.
    Dialog(FetchError),
}

fn describe_data(list_age_secs: Option<u64>) -> String {
    match list_age_secs {
        Some(age_secs) => format!("cached data from {}", net::format_age(age_secs)),
        None => "the data loaded earlier".to_owned(),
    }
}

pub fn plan_update(
    source: Source,
    have_list: bool,
    list_age_secs: Option<u64>,
    result: FetchResult,
) -> OnlineUpdate {
    match result {
        Ok(apps) => OnlineUpdate::Fresh(apps),
        Err(error) if !have_list => OnlineUpdate::Dialog(error),
        Err(FetchError::AuthExpired) => OnlineUpdate::KeepWithStatus(format!(
            "The {} cookie is missing or expired - click Cookie to paste a new one. Showing {}.",
            source.label(),
            describe_data(list_age_secs)
        )),
        Err(FetchError::Failed(_)) => OnlineUpdate::KeepWithStatus(format!(
            "Could not reach {} - showing {}.",
            source.label(),
            describe_data(list_age_secs)
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppVendor;
    use std::time::Duration;

    fn app() -> OnlineFoundApp {
        OnlineFoundApp {
            vendor: AppVendor::Adobe,
            version: "1.0".to_owned(),
            name: "Adobe Test".to_owned(),
            magnet: "magnet:?x".to_owned(),
            posted_at: 1,
        }
    }

    fn wait(loader: &mut OnlineLoader) -> Option<LoadOutcome> {
        for _ in 0..500 {
            if let Some(outcome) = loader.poll() {
                return Some(outcome);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    #[test]
    fn delivers_the_result_of_the_current_request() {
        let mut loader = OnlineLoader::new();
        assert!(!loader.is_in_flight());
        loader.start(Source::RuTracker, || Ok(vec![app()]));
        assert!(loader.is_in_flight());
        let outcome = wait(&mut loader).expect("outcome");
        assert_eq!(outcome.source, Source::RuTracker);
        assert_eq!(outcome.result.expect("ok").len(), 1);
        assert!(!loader.is_in_flight());
    }

    #[test]
    fn a_superseded_request_is_dropped() {
        let mut loader = OnlineLoader::new();
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        loader.start(Source::RuTracker, move || {
            gate_rx.recv().ok();
            Ok(vec![app()])
        });
        loader.start(Source::UzTracker, || Err(FetchError::AuthExpired));

        let outcome = wait(&mut loader).expect("outcome");
        assert_eq!(outcome.source, Source::UzTracker);
        assert!(matches!(outcome.result, Err(FetchError::AuthExpired)));

        gate_tx.send(()).unwrap(); // let the old request finish
        std::thread::sleep(Duration::from_millis(100));
        assert!(loader.poll().is_none(), "the old result must not surface");
        assert!(!loader.is_in_flight());
    }

    #[test]
    fn a_panicking_fetch_becomes_an_error() {
        let mut loader = OnlineLoader::new();
        loader.start(Source::RuTracker, || -> FetchResult { panic!("boom") });
        let outcome = wait(&mut loader).expect("outcome");
        assert!(matches!(outcome.result, Err(FetchError::Failed(_))));
        assert!(!loader.is_in_flight());
    }

    #[test]
    fn fresh_data_replaces_the_list() {
        let update = plan_update(Source::RuTracker, true, Some(5), Ok(vec![app()]));
        assert!(matches!(update, OnlineUpdate::Fresh(ref apps) if apps.len() == 1));
    }

    #[test]
    fn a_failure_with_a_cached_list_only_changes_the_status() {
        let age = 3 * 3600 + 10;
        let update = plan_update(
            Source::RuTracker,
            true,
            Some(age),
            Err(FetchError::Failed("timeout".to_owned())),
        );
        match update {
            OnlineUpdate::KeepWithStatus(status) => {
                assert!(status.contains("rutracker.ru"), "{status}");
                assert!(status.contains(&net::format_age(age)), "{status}");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_failure_after_a_live_load_keeps_the_earlier_data() {
        let update = plan_update(
            Source::RuTracker,
            true,
            None,
            Err(FetchError::Failed("timeout".to_owned())),
        );
        match update {
            OnlineUpdate::KeepWithStatus(status) => assert!(status.contains("loaded earlier"), "{status}"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn an_expired_cookie_with_a_list_asks_for_a_new_cookie_in_the_status() {
        let update = plan_update(Source::UzTracker, true, Some(60), Err(FetchError::AuthExpired));
        match update {
            OnlineUpdate::KeepWithStatus(status) => {
                assert!(status.contains("uztracker.me"), "{status}");
                assert!(status.contains("Cookie"), "{status}");
                assert!(status.contains(&net::format_age(60)), "{status}");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_failure_without_any_list_opens_the_dialog() {
        let failed = plan_update(
            Source::RuTracker,
            false,
            None,
            Err(FetchError::Failed("boom".to_owned())),
        );
        assert!(matches!(failed, OnlineUpdate::Dialog(FetchError::Failed(ref m)) if m == "boom"));
        let expired = plan_update(Source::UzTracker, false, None, Err(FetchError::AuthExpired));
        assert!(matches!(expired, OnlineUpdate::Dialog(FetchError::AuthExpired)));
    }
}
