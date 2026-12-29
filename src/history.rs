//! Only paths of applications launched through QuickShell are stored.
//! Resolve each path against the current app index before displaying or launching it.
use crate::search::{Index, Item, Kind, Results};
use std::{fs, io, path::PathBuf};

const LIMIT: usize = 10;

#[derive(Default)]
pub struct History {
    paths: Vec<PathBuf>,
}

fn location() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("quickshell-apps.txt"))
}

impl History {
    pub fn load() -> Self {
        let contents = location().and_then(fs::read_to_string).unwrap_or_default();
        Self::decode(&contents)
    }

    fn decode(contents: &str) -> Self {
        let mut paths = Vec::new();
        for line in contents.lines().take(LIMIT) {
            let path = PathBuf::from(line);
            if path.is_absolute() && !paths.contains(&path) {
                paths.push(path);
            }
        }
        Self { paths }
    }

    pub fn record(&mut self, item: &Item, reveal: bool) -> bool {
        if item.kind != Kind::App || reveal {
            return false;
        }
        self.paths.retain(|p| *p != item.path);
        self.paths.insert(0, item.path.clone());
        self.paths.truncate(LIMIT);
        true
    }

    pub fn recent(&self, index: &Index, filter: Option<Kind>) -> Results {
        if filter.is_some_and(|kind| kind != Kind::App) {
            return Results::default();
        }
        let items: Vec<_> = self
            .paths
            .iter()
            .filter_map(|path| index.apps.get(path).cloned())
            .collect();
        Results {
            total: items.len(),
            items,
        }
    }

    pub fn clear(&mut self) {
        self.paths.clear();
    }

    fn encode(&self) -> String {
        self.paths
            .iter()
            .filter_map(|path| path.to_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn save(&self) -> io::Result<()> {
        fs::write(location()?, self.encode())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, kind: Kind) -> Item {
        Item {
            title: title.into(),
            kind,
            path: PathBuf::from(r"C:\Test Apps").join(title),
        }
    }

    #[test]
    fn recent_apps_round_trip_newest_first_and_relaunch_moves_to_top() {
        let mut h = History::default();
        let mut ix = Index::default();
        let a = item("Notepad", Kind::App);
        let b = item("Calculator", Kind::App);
        ix.add(a.clone());
        ix.add(b.clone());
        assert_eq!(h.recent(&ix, None).total, 0);
        for app in [&a, &b, &a] {
            assert!(h.record(app, false));
        }
        let mut loaded = History::decode(&h.encode());
        let recent = loaded.recent(&ix, None);
        assert_eq!(recent.total, 2);
        assert_eq!(*recent.items[0], a);
        assert_eq!(*recent.items[1], b);
        assert_eq!(loaded.recent(&ix, Some(Kind::File)).total, 0);
        loaded.clear();
        assert!(loaded.encode().is_empty());
    }

    #[test]
    fn files_folders_reveals_and_unindexed_paths_never_become_launchers() {
        let mut h = History::default();
        assert!(!h.record(&item("report.pdf", Kind::File), false));
        assert!(!h.record(&item("docs", Kind::Folder), false));
        assert!(!h.record(&item("Notepad", Kind::App), true));
        assert!(h.encode().is_empty());
        let h = History::decode("app\topen calc\nC:\\unknown.exe\nC:\\Test Apps\\report.pdf");
        let mut ix = Index::default();
        ix.add(item("report.pdf", Kind::File));
        assert_eq!(h.recent(&ix, None).total, 0);
    }

    #[test]
    fn app_history_is_bounded() {
        let mut h = History::default();
        for n in 0..20 {
            h.record(&item(&n.to_string(), Kind::App), false);
        }
        assert_eq!(h.paths.len(), LIMIT);
        assert!(h.paths[0].ends_with("19"));
    }
}
