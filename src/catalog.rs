use crate::search::{Index, Item, Kind};
use std::collections::HashSet;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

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
        self.walk(roots, programs, cancel, None, |_| {});
    }

    pub fn walk(
        &mut self,
        roots: Vec<PathBuf>,
        programs: bool,
        cancel: &AtomicBool,
        excluded: Option<&Path>,
        mut publish: impl FnMut(&Index),
    ) {
        let mut pending = roots;
        let mut last = Instant::now();
        let mut count = self.index.count;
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
            let base = pending.len();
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
                let filename = entry.file_name();
                let Some(title) = filename.to_str() else {
                    // Never turn an invalid filename into a different launch target.
                    self.index.skipped += 1;
                    continue;
                };
                let kind = if meta.is_dir() {
                    let path = entry.path();
                    if [".git", "node_modules", "target"]
                        .iter()
                        .any(|n| title.eq_ignore_ascii_case(n))
                        || excluded.is_some_and(|dir| {
                            path.as_os_str().eq_ignore_ascii_case(dir.as_os_str())
                        })
                    {
                        continue;
                    }
                    pending.push(path);
                    Kind::Folder
                } else if extension_is(Path::new(title), "exe") {
                    Kind::App
                } else {
                    Kind::File
                };
                if programs {
                    if kind == Kind::File && extension_is(Path::new(title), "lnk") {
                        let stem = Path::new(title)
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        self.app(stem, entry.path());
                    }
                } else {
                    self.index.add_entry(&folder, title, kind);
                    if self.index.count - count >= 4096
                        && last.elapsed() >= Duration::from_millis(300)
                    {
                        self.index.compact_tail();
                        publish(&self.index);
                        last = Instant::now();
                        count = self.index.count;
                    }
                }
            }
            // The stack is LIFO. Visit common game libraries before asset-heavy directories.
            if folder.parent().is_none() {
                pending[base..].sort_by_key(|dir| {
                    dir.file_name().is_some_and(|s| {
                        ["Games", "SteamLibrary", "XboxGames", "Users"]
                            .iter()
                            .any(|n| s.eq_ignore_ascii_case(n))
                    })
                });
            }
        }
        self.index.compact_tail();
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
