//! Background discovery thread: a 2 s process scan plus foreground and idle
//! sampling. The foreground WinEvent hook updates an atomic immediately; the
//! bounded 500 ms sample is a fallback, not a second source of truth.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use signal_core::config::LogLevel;

use crate::logging::now_ms;
use crate::platform::process::{self, ScanCache};
use crate::state::{AppState, EngineMsg};

pub struct Monitor {
    stop: Arc<AtomicBool>,
    watched: Arc<RwLock<BTreeSet<String>>>,
    join: Option<JoinHandle<()>>,
}

impl Monitor {
    pub fn start(
        state: Arc<AppState>,
        tx: std::sync::mpsc::Sender<EngineMsg>,
        initial_watched: BTreeSet<String>,
    ) -> Result<Self, String> {
        crate::platform::foreground::install();
        let stop = Arc::new(AtomicBool::new(false));
        let watched = Arc::new(RwLock::new(initial_watched));
        let stop_thread = stop.clone();
        let watched_thread = watched.clone();
        let join = std::thread::Builder::new()
            .name("signal-monitor".into())
            .spawn(move || {
                let mut cache = ScanCache::default();
                let mut last_scan = Instant::now() - Duration::from_secs(10);
                let mut last_tick = Instant::now();
                let mut last_foreground: Option<u32> = None;
                let mut last_sent = Instant::now() - Duration::from_secs(10);
                let mut processes = Vec::new();
                let mut processes_taken_at_ms = 0;
                let mut generation = 0;
                let mut sequence = 0;
                let mut slow_logged = Instant::now() - Duration::from_secs(60);

                while !stop_thread.load(Ordering::Relaxed) {
                    let loop_started = Instant::now();
                    let elapsed = loop_started.duration_since(last_tick);
                    let resumed = elapsed > Duration::from_secs(6);
                    last_tick = loop_started;

                    if resumed {
                        generation = state.begin_discovery_resume();
                    }
                    let scanned = resumed || last_scan.elapsed() >= Duration::from_secs(2);
                    if scanned {
                        let names = watched_thread
                            .read()
                            .map(|guard| guard.clone())
                            .unwrap_or_default();
                        let (scanned, scan_ms) = process::scan_universal(&names, &mut cache);
                        if scan_ms > 250 && slow_logged.elapsed() > Duration::from_secs(60) {
                            slow_logged = Instant::now();
                            state.log(
                                LogLevel::Warn,
                                "monitor",
                                &format!("process scan took {scan_ms} ms"),
                            );
                        }
                        processes = scanned;
                        processes_taken_at_ms = now_ms();
                        last_scan = Instant::now();
                    }
                    if stop_thread.load(Ordering::Relaxed) {
                        break;
                    }

                    let foreground = crate::platform::foreground::current_pid();
                    let foreground_changed = foreground != last_foreground;
                    last_foreground = foreground;

                    if scanned
                        || foreground_changed
                        || last_sent.elapsed() >= Duration::from_secs(2)
                    {
                        let snapshot = signal_core::discovery::DiscoverySnapshot {
                            taken_at_ms: now_ms(),
                            processes_taken_at_ms,
                            processes: processes.clone(),
                            foreground_pid: foreground,
                            idle_ms: crate::platform::foreground::idle_ms(),
                            resumed_from_sleep: false,
                        };
                        sequence += 1;
                        if tx
                            .send(EngineMsg::Discovery {
                                generation,
                                sequence,
                                snapshot,
                            })
                            .is_err()
                        {
                            break;
                        }
                        last_sent = Instant::now();
                    }

                    let spent = loop_started.elapsed();
                    if spent < Duration::from_millis(500) {
                        std::thread::park_timeout(Duration::from_millis(500) - spent);
                    }
                }
            })
            .map_err(|_| "could not start the discovery thread".to_string())?;

        Ok(Self {
            stop,
            watched,
            join: Some(join),
        })
    }

    pub fn watched_handle(&self) -> Arc<RwLock<BTreeSet<String>>> {
        self.watched.clone()
    }

    pub fn stop(&mut self) {
        let _ = self.stop_with_timeout(std::time::Duration::from_secs(2));
    }

    /// Bounded stop. Returns false when the monitor did not finish in time; the
    /// caller records the incomplete teardown instead of pretending it joined.
    pub fn stop_with_timeout(&mut self, timeout: std::time::Duration) -> bool {
        self.stop.store(true, Ordering::Relaxed);
        let Some(join) = self.join.take() else {
            return true;
        };
        join.thread().unpark();
        let deadline = Instant::now() + timeout;
        while !join.is_finished() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        join.join().is_ok()
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop();
    }
}
