use crate::search::{Index, Item, Kind};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const HIDDEN_SYSTEM_OR_REPARSE: u32 = 0x2 | 0x4 | 0x400;

#[derive(Default)]
pub struct Catalog {
    pub index: Index,
    apps: HashSet<String>,
    pub visited: HashMap<Arc<Path>, u64>,
    pub exclusions: Vec<PathBuf>,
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
        let mut names = crate::search::Builder::default();
        let mut pending = roots;
        let mut last = Instant::now();
        let mut count = self.index.count;
        while let Some(folder) = pending.pop() {
            if cancel.load(Ordering::Relaxed) {
                names.flush(&mut self.index);
                return;
            }
            if self.visited.contains_key(folder.as_path())
                || self.exclusions.iter().any(|p| folder.starts_with(p))
            {
                continue;
            }
            let stamp = fs::symlink_metadata(&folder)
                .map(|m| m.last_write_time())
                .unwrap_or(0);
            let entries = match fs::read_dir(&folder) {
                Ok(v) => v,
                Err(err) => {
                    self.index.issue(&folder, err);
                    continue;
                }
            };
            let dir: Arc<Path> = Arc::from(folder.as_path());
            self.visited.insert(dir.clone(), stamp);
            let base = pending.len();
            for entry in entries {
                if cancel.load(Ordering::Relaxed) {
                    names.flush(&mut self.index);
                    return;
                }
                let entry = match entry {
                    Ok(v) => v,
                    Err(err) => {
                        self.index.issue(&folder, err);
                        continue;
                    }
                };
                let meta = match entry.metadata() {
                    Ok(v) => v,
                    Err(err) => {
                        self.index.issue(&entry.path(), err);
                        continue;
                    }
                };
                if meta.file_attributes() & HIDDEN_SYSTEM_OR_REPARSE != 0 {
                    continue;
                }
                let filename = entry.file_name();
                let Some(title) = filename.to_str() else {
                    // Never turn an invalid filename into a different launch target.
                    self.index.issue(&entry.path(), "Invalid Unicode filename");
                    continue;
                };
                let kind = if meta.is_dir() {
                    let path = entry.path();
                    if self.exclusions.contains(&path)
                        || [".git", "node_modules", "target"]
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
                    names.add_dated(
                        &mut self.index,
                        &dir,
                        title,
                        kind,
                        meta.len(),
                        meta.modified().map(crate::search::day).unwrap_or(0),
                    );
                    if self.index.count - count >= 4096
                        && last.elapsed() >= Duration::from_millis(300)
                    {
                        names.flush(&mut self.index);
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
        names.flush(&mut self.index);
    }

    // A name change affects the directory listing and, if a directory went
    // away, every indexed descendant. Leave unaffected immutable blocks shared.
    pub fn refresh(
        &mut self,
        changed: HashSet<PathBuf>,
        roots: &[PathBuf],
        cancel: &AtomicBool,
        excluded: Option<&Path>,
    ) -> bool {
        let mut dirty = HashSet::new();
        for path in changed {
            if self.visited.contains_key(path.as_path()) || roots.contains(&path) {
                dirty.insert(path.clone());
            }
            if let Some(parent) = path.parent()
                && self.visited.contains_key(parent)
            {
                dirty.insert(parent.to_owned());
            }
        }
        if dirty.is_empty() {
            return false;
        }
        let removed: HashSet<PathBuf> = dirty
            .iter()
            .filter(|p| {
                fs::symlink_metadata(p).map_or(true, |m| {
                    !m.is_dir()
                        || (!roots.contains(p)
                            && m.file_attributes() & HIDDEN_SYSTEM_OR_REPARSE != 0)
                })
            })
            .cloned()
            .collect();
        let gone = |p: &Path| !removed.is_empty() && p.ancestors().any(|a| removed.contains(a));
        self.index
            .remove_directories(|dir| dirty.contains(dir) || gone(dir));
        self.visited
            .retain(|dir, _| !dirty.contains(dir.as_ref()) && !gone(dir));
        let mut pending: Vec<_> = dirty.into_iter().filter(|dir| !gone(dir)).collect();
        pending.sort();
        self.walk(pending, false, cancel, excluded, |_| {});
        true
    }

    pub fn outdated(&self, cancel: &AtomicBool) -> HashSet<PathBuf> {
        let mut paths = HashSet::new();
        for (dir, stamp) in &self.visited {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if *stamp == 0
                || fs::symlink_metadata(dir)
                    .map_or(true, |m| !m.is_dir() || m.last_write_time() != *stamp)
            {
                paths.insert(dir.to_path_buf());
            }
        }
        paths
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
        assert!(catalog.index.issues[0].contains("does-not-exist"));
        assert_eq!(
            catalog.index.drive_counts().iter().sum::<usize>(),
            catalog.index.count
        );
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
