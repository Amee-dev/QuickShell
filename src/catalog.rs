use crate::search::{Index, Item, Kind};
use std::collections::HashSet;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const HIDDEN_SYSTEM_OR_REPARSE: u32 = 0x2 | 0x4 | 0x400;

#[derive(Default)]
pub struct Catalog {
    pub index: Index,
    apps: HashSet<String>,
    visited: HashSet<PathBuf>,
}

impl Catalog {
    pub fn app(&mut self, title: String, path: PathBuf) {
        if self.apps.insert(title.to_lowercase()) {
            self.index.add(Item {
                title,
                path,
                kind: Kind::App,
            });
        }
    }

    pub fn scan(&mut self, roots: Vec<PathBuf>, programs: bool, cancel: &AtomicBool) {
        let mut pending = roots;
        while let Some(folder) = pending.pop() {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if !self.visited.insert(folder.clone()) {
                continue;
            }
            let Ok(entries) = fs::read_dir(&folder) else {
                self.index.skipped += 1;
                continue;
            };
            for entry in entries {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(entry) = entry else {
                    self.index.skipped += 1;
                    continue;
                };
                let Ok(meta) = entry.metadata() else {
                    self.index.skipped += 1;
                    continue;
                };
                if meta.file_attributes() & HIDDEN_SYSTEM_OR_REPARSE != 0 {
                    continue;
                }
                let path = entry.path();
                let title = entry.file_name().to_string_lossy().into_owned();
                let kind = if meta.is_dir() {
                    if matches!(title.as_str(), ".git" | "node_modules" | "target") {
                        continue;
                    }
                    pending.push(path.clone());
                    Kind::Folder
                } else {
                    Kind::File
                };
                if programs {
                    if kind == Kind::File && extension_is(&path, "lnk") {
                        let stem = path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        self.app(stem, path);
                    }
                } else {
                    self.index.add(Item { title, path, kind });
                }
            }
        }
    }
}

fn extension_is(path: &Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::Query;

    #[test]
    fn nested_scan_deduplicates_overlapping_roots_and_skips_output() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut catalog = Catalog::default();
        catalog.scan(
            vec![root.join("src"), root.clone(), root.join("does-not-exist")],
            false,
            &AtomicBool::new(false),
        );
        assert_eq!(catalog.index.skipped, 1);
        let hits = catalog.index.search(&Query::parse("main.rs", None));
        assert_eq!(hits.total, 1);
        assert_eq!(hits.items[0].path, root.join("src/main.rs"));
        assert_eq!(catalog.index.search(&Query::parse("*.pdb", None)).total, 0);
    }

    #[test]
    fn cancelled_walk_adds_nothing() {
        let mut catalog = Catalog::default();
        catalog.scan(vec![".".into()], false, &AtomicBool::new(true));
        assert_eq!(catalog.index.count, 0);
    }
}
