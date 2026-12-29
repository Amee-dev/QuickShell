use crate::{
    search::{Index, Query, Results},
    windows,
};
use eframe::egui;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

struct Request {
    generation: u64,
    index: Arc<Index>,
    query: Query,
}

pub struct Engine {
    ctx: egui::Context,
    pub index: Arc<Index>,
    pub scanning: bool,
    scan_rx: Receiver<(Index, bool)>,
    cancel: Arc<AtomicBool>,
    generation: u64,
    tx: Sender<Request>,
    rx: Receiver<(u64, Results)>,
}

impl Engine {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, requests) = mpsc::channel::<Request>();
        let (responses, rx) = mpsc::channel();
        let repaint = ctx.clone();
        thread::spawn(move || {
            while let Ok(first) = requests.recv() {
                let job = requests.try_iter().last().unwrap_or(first);
                let results = job.index.search(&job.query);
                if responses.send((job.generation, results)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        Self {
            ctx,
            tx,
            rx,
            index: Arc::default(),
            scanning: false,
            scan_rx: mpsc::channel().1,
            cancel: Arc::default(),
            generation: 0,
        }
    }

    pub fn scan(&mut self, custom: Option<PathBuf>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.scan_rx = rx;
        self.scanning = true;
        self.index = Arc::default();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let mut catalog = windows::programs(&cancel);
            if tx.send((catalog.index.clone(), false)).is_err() {
                return;
            }
            ctx.request_repaint();
            let roots = custom
                .map(|p| vec![p])
                .unwrap_or_else(windows::default_roots);
            catalog.scan(roots, false, &cancel);
            let _ = tx.send((catalog.index, true));
            ctx.request_repaint();
        });
    }

    pub fn updated(&mut self) -> bool {
        if let Some((index, done)) = self.scan_rx.try_iter().last() {
            self.index = Arc::new(index);
            self.scanning = !done;
            return true;
        }
        false
    }

    pub fn submit(&mut self, query: Query) {
        self.generation += 1;
        if query.text.is_empty() {
            return;
        }
        let _ = self.tx.send(Request {
            generation: self.generation,
            index: self.index.clone(),
            query,
        });
    }

    pub fn results(&self) -> Option<Results> {
        self.rx
            .try_iter()
            .filter(|(id, _)| *id == self.generation)
            .map(|(_, r)| r)
            .last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Item, Kind};

    #[test]
    fn stale_replies_do_not_replace_the_current_query() {
        let mut engine = Engine::new(egui::Context::default());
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
}
