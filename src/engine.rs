use crate::{
    search::{Index, Query, Results},
    windows,
};
use eframe::egui;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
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

pub struct Engine {
    pub wake: Wake,
    pub index: Arc<Index>,
    pub scanning: bool,
    scan_rx: Receiver<(Index, bool, String)>,
    cancel: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    pub drives: String,
    tx: Sender<Request>,
    rx: Receiver<(u64, Results)>,
}

impl Engine {
    pub fn new() -> Self {
        let (tx, requests) = mpsc::channel::<Request>();
        let (responses, rx) = mpsc::channel();
        let wake = Wake::default();
        let repaint = wake.clone();
        let generation = Arc::new(AtomicU64::new(0));
        let latest = generation.clone();
        thread::spawn(move || {
            while let Ok(first) = requests.recv() {
                let job = requests.try_iter().last().unwrap_or(first);
                let Some(results) = job.index.search_until(&job.query, || {
                    latest.load(Ordering::Relaxed) != job.generation
                }) else {
                    continue;
                };
                if responses.send((job.generation, results)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        Self {
            wake,
            tx,
            rx,
            index: Arc::default(),
            scanning: false,
            scan_rx: mpsc::channel().1,
            cancel: Arc::default(),
            generation,
            drives: String::new(),
        }
    }

    pub fn release(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.index = Arc::default();
        self.scan_rx = mpsc::channel().1;
        self.scanning = false;
        self.rx.try_iter().for_each(drop);
    }

    pub fn scan(&mut self, custom: Option<PathBuf>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.scan_rx = rx;
        self.scanning = true;
        self.index = Arc::default();
        let ctx = self.wake.clone();
        self.drives.clear();
        thread::spawn(move || {
            let mut catalog = windows::programs(&cancel);
            let excluded = if custom.is_none() {
                windows::windows_dir()
            } else {
                None
            };
            let roots = custom
                .map(|p| vec![p])
                .unwrap_or_else(windows::default_roots);
            let drives = roots
                .iter()
                .filter(|p| p.parent().is_none())
                .map(|p| p.display().to_string().trim_end_matches('\\').to_owned())
                .collect::<Vec<_>>()
                .join("  ");
            let publish = |index: &Index| {
                if tx.send((index.clone(), false, drives.clone())).is_ok() {
                    ctx.request_repaint();
                }
            };
            publish(&catalog.index);
            catalog.walk(roots, false, &cancel, excluded.as_deref(), |ix| {
                if ctx.attached() {
                    publish(ix);
                }
            });
            if tx.send((catalog.index, true, drives)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub fn updated(&mut self) -> bool {
        if let Some((index, done, drives)) = self.scan_rx.try_iter().last() {
            self.index = Arc::new(index);
            self.scanning = !done;
            self.drives = drives;
            return true;
        }
        false
    }

    pub fn submit(&mut self, query: Query) {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        if query.text.is_empty() {
            return;
        }
        let _ = self.tx.send(Request {
            generation,
            index: self.index.clone(),
            query,
        });
    }

    pub fn results(&self) -> Option<Results> {
        self.rx
            .try_iter()
            .filter(|(id, _)| *id == self.generation.load(Ordering::Relaxed))
            .map(|(_, r)| r)
            .last()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Item, Kind};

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
}
