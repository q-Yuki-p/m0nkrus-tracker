//! A provider shares only overlapping requests. Once the last waiter leaves,
//! the weak reference expires and the next refresh starts a new download.
use std::sync::{Arc, LazyLock, Mutex, OnceLock, Weak};

use crate::{loader::FetchResult, model::OnlineFoundApp, source::Source};

#[derive(Default)]
pub struct Coordinator {
    current: Mutex<Weak<OnceLock<FetchResult>>>,
}

pub fn for_source(source: Source) -> &'static Coordinator {
    static UZ: LazyLock<Coordinator> = LazyLock::new(Coordinator::default);
    static RU: LazyLock<Coordinator> = LazyLock::new(Coordinator::default);
    match source {
        Source::UzTracker => &UZ,
        Source::RuTracker => &RU,
    }
}

impl Coordinator {
    pub fn invalidate(&self) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = Weak::new();
    }

    pub fn run(
        &self,
        fetch: impl FnOnce() -> FetchResult,
        save: impl FnOnce(&[OnlineFoundApp]),
    ) -> FetchResult {
        let job = {
            let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
            current.upgrade().unwrap_or_else(|| {
                let job = Arc::new(OnceLock::new());
                *current = Arc::downgrade(&job);
                job
            })
        };
        job.get_or_init(|| {
            let apps = fetch()?;
            // Serialize the ownership check and the write with cookie changes.
            let current = self.current.lock().unwrap_or_else(|e| e.into_inner());
            if current.ptr_eq(&Arc::downgrade(&job)) {
                save(&apps);
            }
            Ok(apps)
        }).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net;
    use std::sync::{Arc, mpsc};

    #[test]
    fn simultaneous_calls_share_one_fetch_and_one_write() {
        let slot = Coordinator::default();
        let (ready, started) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        std::thread::scope(|s| {
            let first = s.spawn(|| slot.run(move || {
                ready.send(()).unwrap();
                wait.recv().unwrap();
                Ok(vec![])
            }, |_| {}));
            started.recv().unwrap();
            let second = s.spawn(|| slot.run(|| panic!("duplicate download"), |_| panic!("duplicate write")));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while slot.current.lock().unwrap().strong_count() < 2 && std::time::Instant::now() < deadline {
                std::thread::yield_now();
            }
            resume.send(()).unwrap();
            first.join().unwrap().unwrap();
            second.join().unwrap().unwrap();
        });
        assert!(slot.run(|| Err(net::FetchError::AuthExpired), |_| panic!()).is_err());
    }

    #[test]
    fn cookie_change_prevents_old_cache_write() {
        let slot = Arc::new(Coordinator::default());
        let (ready, started) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        let old = Arc::clone(&slot);
        let first = std::thread::spawn(move || old.run(|| {
            ready.send(()).unwrap();
            wait.recv().unwrap();
            Ok(vec![])
        }, |_| panic!("stale write")));
        started.recv().unwrap();
        slot.invalidate();
        let mut saved = false;
        slot.run(|| Ok(vec![]), |_| saved = true).unwrap();
        resume.send(()).unwrap();
        first.join().unwrap().unwrap();
        assert!(saved);
    }
}
