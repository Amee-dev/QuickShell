//! Background indexing and search coordination.
//!
//! The scanner publishes immutable snapshots through a single replaceable slot.
//! The search worker borrows one snapshot per request and skips older requests
//! already in the queue. Every new query or release invalidates the last reply.
//! Keep the generation check under the reply lock so a late wildcard result
//! cannot keep a released index alive while the launcher is in the tray.
use crate::{
    search::cache,
    search::{Index, Query, Results},
    settings::Settings,
    watch::{Stop, Watch},
    windows,
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Sender},
    },
    thread,
};

struct Request {
    generation: u64,
    index: Arc<Index>,
    query: Query,
}

// Workers outlive an individual window. Release the renderer while in the tray.
#[derive(Default, Clone)]
pub struct Wake(Arc<Mutex<Option<egui::Context>>>);
impl Wake {
    pub fn set(&self, ctx: Option<egui::Context>) {
        *self.0.lock().unwrap() = ctx;
    }
    fn attached(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }
    pub fn request_repaint(&self) {
        if let Some(ctx) = self.0.lock().unwrap().as_ref() {
            ctx.request_repaint();
        }
    }
}

type Snapshot = Arc<Mutex<Option<(Index, bool, String)>>>;
// Wildcard results share index blocks. Serialize publication with invalidation
// so a late reply cannot pin an old index after the idle timer fires.
#[derive(Default)]
struct Reply(Mutex<Option<Results>>);
impl Reply {
    fn publish(&self, latest: &AtomicU64, id: u64, hits: Results) -> bool {
        let mut slot = self.0.lock().unwrap();
        if latest.load(Ordering::Relaxed) != id {
            return false;
        }
        *slot = Some(hits);
        true
    }
    fn invalidate(&self, latest: &AtomicU64) -> u64 {
        let id = latest.fetch_add(1, Ordering::Relaxed) + 1;
        self.0.lock().unwrap().take();
        id
    }
}

pub struct Engine {
    pub wake: Wake,
    pub index: Arc<Index>,
    pub scanning: bool,
    scan_rx: Snapshot,
    cancel: Arc<AtomicBool>,
    stop: Option<Stop>,
    pub settings: Settings,
    generation: Arc<AtomicU64>,
    pub drives: String,
    tx: Sender<Request>,
    pub latency: Option<std::time::Duration>,
    submitted: Option<std::time::Instant>,
    reply: Arc<Reply>,
}

impl Engine {
    pub fn new() -> Self {
        let (tx, requests) = mpsc::channel::<Request>();
        let reply = Arc::new(Reply::default());
        let responses = reply.clone();
        let wake = Wake::default();
        let repaint = wake.clone();
        let generation = Arc::new(AtomicU64::new(0));
        let latest = generation.clone();
        thread::spawn(move || {
            while let Ok(first) = requests.recv() {
                let job = requests.try_iter().last().unwrap_or(first);
                let cancelled = || latest.load(Ordering::Relaxed) != job.generation;
                let found = if let Some(path) = &job.query.browse {
                    windows::browse(path, job.query.kind, cancelled)
                } else {
                    job.index.search_until(&job.query, cancelled)
                };
                let Some(mut results) = found else {
                    continue;
                };
                job.index.suggest(&job.query, &mut results);
                if responses.publish(&latest, job.generation, results) {
                    repaint.request_repaint();
                }
            }
        });
        Self {
            wake,
            tx,
            latency: None,
            submitted: None,
            reply,
            index: Arc::default(),
            scanning: false,
            scan_rx: Default::default(),
            cancel: Arc::default(),
            stop: None,
            settings: Settings::default(),
            generation,
            drives: String::new(),
        }
    }

    pub fn release(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(stop) = self.stop.take() {
            stop.signal();
        }
        self.reply.invalidate(&self.generation);
        self.index = Arc::default();
        self.scan_rx = Default::default();
        self.scanning = false;
    }

    pub fn scan(&mut self, custom: Option<PathBuf>) {
        self.start(custom, false);
    }
    pub fn start(&mut self, custom: Option<PathBuf>, force: bool) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(stop) = self.stop.take() {
            stop.signal();
        }
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        self.scan_rx = Default::default();
        let slot = self.scan_rx.clone();
        self.scanning = true;
        self.index = Arc::default();
        let ctx = self.wake.clone();
        self.drives.clear();
        let settings = self.settings.clone();
        self.stop = if settings.live { Stop::new() } else { None };
        let stop = self.stop.clone();
        thread::spawn(move || {
            let started = std::time::Instant::now();
            let mut catalog = windows::programs(&cancel);
            let excluded = if custom.is_none() {
                windows::windows_dir()
            } else {
                None
            };
            let default_scope = custom.is_none();
            let mut roots = custom
                .map(|p| vec![p])
                .unwrap_or_else(windows::default_roots);
            if default_scope {
                roots.retain(|dir| {
                    dir.to_string_lossy()
                        .chars()
                        .next()
                        .is_none_or(|c| !settings.ignored.contains(c.to_ascii_uppercase()))
                });
            }
            catalog.exclusions = settings.exclusions;
            let menu = windows::menu_roots();
            let mut watch = stop.map(|stop| {
                let mut monitored = roots.clone();
                monitored.extend(menu.iter().cloned());
                Watch::new(&monitored, stop)
            });
            let cache_path = if settings.cache && default_scope {
                windows::index_file(settings.portable)
            } else {
                None
            };
            let drives = roots
                .iter()
                .filter(|p| p.parent().is_none())
                .map(|p| p.display().to_string().trim_end_matches('\\').to_owned())
                .collect::<Vec<_>>()
                .join("  ");
            let publish = |index: &Index, done: bool| {
                if !cancel.load(Ordering::Relaxed) {
                    *slot.lock().unwrap() = Some((index.clone(), done, drives.clone()));
                    ctx.request_repaint();
                }
            };
            publish(&catalog.index, false);
            let restored = !force
                && cache_path
                    .as_ref()
                    .is_some_and(|p| cache::load(p, &roots, &mut catalog, &cancel).is_ok());
            if restored {
                publish(&catalog.index, false);
                let dirty = catalog.outdated(&cancel);
                catalog.refresh(dirty, &roots, &cancel, excluded.as_deref());
            } else {
                catalog.walk(roots.clone(), false, &cancel, excluded.as_deref(), |ix| {
                    if ctx.attached() {
                        publish(ix, false);
                    }
                });
            }
            catalog.index.elapsed_ms = started.elapsed().as_millis();
            catalog.index.restored = restored;
            publish(&catalog.index, true);
            if !restored
                && let Some(p) = &cache_path
                && !cancel.load(Ordering::Relaxed)
            {
                let _ = cache::save(p, &roots, &catalog, &cancel);
            }
            while let Some(mut changes) = watch.as_mut().and_then(Watch::next) {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if changes.overflow {
                    changes.paths.extend(catalog.outdated(&cancel));
                }
                let shortcuts = changes.overflow
                    || changes
                        .paths
                        .iter()
                        .any(|p| menu.iter().any(|m| p.starts_with(m)));
                if shortcuts {
                    catalog.index.replace_apps(windows::programs(&cancel).index);
                }
                if catalog.refresh(changes.paths, &roots, &cancel, excluded.as_deref()) || shortcuts
                {
                    publish(&catalog.index, true);
                }
            }
        });
    }

    pub fn updated(&mut self) -> bool {
        if let Some((index, done, drives)) = self.scan_rx.lock().unwrap().take() {
            self.index = Arc::new(index);
            self.scanning = !done;
            self.drives = drives;
            return true;
        }
        false
    }

    pub fn submit(&mut self, query: Query) {
        let generation = self.reply.invalidate(&self.generation);
        if query.text.is_empty() {
            return;
        }
        self.submitted = Some(std::time::Instant::now());
        let _ = self.tx.send(Request {
            generation,
            index: self.index.clone(),
            query,
        });
    }

    pub fn results(&mut self) -> Option<Results> {
        let result = self.reply.0.lock().unwrap().take()?;
        self.latency = self.submitted.take().map(|t| t.elapsed());
        Some(result)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(stop) = self.stop.take() {
            stop.signal();
        }
        self.reply.invalidate(&self.generation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Item, Kind};

    #[test]
    fn late_wildcards_cannot_repopulate_a_released_index() {
        let mut engine = Engine::new();
        Arc::make_mut(&mut engine.index).add_entry(
            std::path::Path::new(r"D:\test"),
            "a.pdf",
            Kind::File,
        );
        let gen_id = engine.generation.load(Ordering::Relaxed);
        let q = Query::parse("*", None);
        let delayed = engine.index.search(&q);
        assert!(
            engine
                .reply
                .publish(&engine.generation, gen_id, engine.index.search(&q))
        );
        engine.release();
        assert!(engine.results().is_none());
        assert!(!engine.reply.publish(&engine.generation, gen_id, delayed));
        assert!(engine.results().is_none());
    }

    #[test]
    fn stale_replies_do_not_replace_the_current_query() {
        let mut engine = Engine::new();
        Arc::make_mut(&mut engine.index).add(Item {
            title: "first".into(),
            path: "first".into(),
            kind: Kind::File,
        });
        engine.submit(Query::parse("first", None));
        engine.submit(Query::parse("second", None));
        let start = std::time::Instant::now();
        loop {
            if let Some(found) = engine.results() {
                assert!(found.items.is_empty());
                break;
            }
            assert!(start.elapsed().as_secs() < 3);
            thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn changing_scope_and_idle_release_drop_obsolete_indexes() {
        let mut engine = Engine::new();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        engine.scan(Some(root.join("src")));
        engine.scan(Some(root.join(r"src\ui")));
        let start = std::time::Instant::now();
        while engine.scanning {
            engine.updated();
            assert!(start.elapsed().as_secs() < 15);
            thread::sleep(std::time::Duration::from_millis(1));
        }
        let hits = engine.index.search(&Query::parse("*.rs", None));
        assert!(hits.len() >= 3);
        assert!(
            (0..hits.len()).all(|i| hits.get(i).unwrap().path.starts_with(root.join(r"src\ui")))
        );
        drop(hits);
        let old = Arc::downgrade(&engine.index);
        engine.release();
        assert!(old.upgrade().is_none());
        assert_eq!(engine.index.count, 0);
        assert!(!engine.updated());
    }

    #[test]
    fn live_directory_changes_and_cancellation() {
        use std::{
            fs,
            path::Path,
            time::{Duration, Instant},
        };
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("qs-watch-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut engine = Engine::new();
        engine.scan(Some(folder.clone()));
        let mut wait = |count: usize| {
            let start = Instant::now();
            loop {
                engine.updated();
                if !engine.scanning
                    && engine.index.search(&Query::parse("*.qstest", None)).len() == count
                {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(12), "No live update");
                thread::sleep(Duration::from_millis(20));
            }
        };
        wait(0);
        let a = folder.join("start.qstest");
        fs::write(&a, "new").unwrap();
        wait(1);
        let b = folder.join("end.txt");
        fs::rename(&a, &b).unwrap();
        wait(0);
        let child = folder.join("sub");
        fs::create_dir(&child).unwrap();
        let inner = child.join("nested.qstest");
        fs::write(&inner, "new").unwrap();
        wait(1);
        fs::remove_file(inner).unwrap();
        fs::remove_dir(child).unwrap();
        wait(0);
        engine.release();
        fs::remove_file(b).unwrap();
        fs::remove_dir(folder).unwrap();
    }
}
