//! Only paths of applications launched through QuickShell are stored.
//! Resolve each path against the current app index before displaying or launching it.
use crate::search::{Index, Item, Kind, Results};
use std::{fs, io, path::PathBuf, sync::Arc};

const LIMIT: usize = 10;

#[derive(Default)]
pub struct History {
    paths: Vec<PathBuf>,
    pub ranks: Arc<Vec<(PathBuf, u32)>>,
}

fn location() -> io::Result<PathBuf> {
    crate::data::path("quickshell-apps.txt")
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
            if (path.is_absolute() || crate::windows::registered(&path)) && !paths.contains(&path) {
                paths.push(path);
            }
        }
        let mut ranks = Vec::new();
        for line in contents
            .lines()
            .filter_map(|s| s.strip_prefix("count\t"))
            .take(128)
        {
            if let Some((n, path)) = line.split_once('\t')
                && let Ok(n) = n.parse::<u32>()
                && (std::path::Path::new(path).is_absolute()
                    || crate::windows::registered(std::path::Path::new(path)))
            {
                ranks.push((path.into(), n));
            }
        }
        Self {
            paths,
            ranks: Arc::new(ranks),
        }
    }

    pub fn record(&mut self, item: &Item, reveal: bool, learn: bool) -> bool {
        if item.kind != Kind::App || reveal {
            return false;
        }
        if learn {
            let n = self
                .ranks
                .iter()
                .find(|(p, _)| *p == item.path)
                .map_or(1, |(_, n)| n.saturating_add(1));
            let ranks = Arc::make_mut(&mut self.ranks);
            ranks.retain(|(p, _)| *p != item.path);
            ranks.insert(0, (item.path.clone(), n));
            ranks.truncate(128);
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
            .filter_map(|path| index.recent_app(path))
            .collect();
        Results::recent(items)
    }

    pub fn forget(&mut self, item: &Item) {
        self.paths.retain(|path| *path != item.path);
        Arc::make_mut(&mut self.ranks).retain(|(path, _)| *path != item.path);
    }

    pub fn clear(&mut self) {
        self.paths.clear();
        self.ranks = Arc::default();
    }

    fn encode(&self) -> String {
        self.paths
            .iter()
            .filter_map(|path| path.to_str().map(str::to_owned))
            .chain(
                self.ranks
                    .iter()
                    .map(|(path, n)| format!("count\t{n}\t{}", path.display())),
            )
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
    fn packaged_app_history_preserves_identity_and_ranking() {
        let mut app = item("Example", Kind::App);
        app.path = r"shell:AppsFolder\Example_1234567890123!App".into();
        let mut h = History::default();
        h.record(&app, false, true);
        let saved = History::decode(&h.encode());
        assert_eq!(saved.paths, h.paths);
        assert_eq!(saved.ranks, h.ranks);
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
            assert!(h.record(app, false, true));
        }
        let mut loaded = History::decode(&h.encode());
        assert_eq!(loaded.ranks[0], (a.path.clone(), 2));
        let recent = loaded.recent(&ix, None);
        assert_eq!(recent.total, 2);
        assert_eq!(*recent.items[0], a);
        assert_eq!(*recent.items[1], b);
        assert_eq!(loaded.recent(&ix, Some(Kind::File)).total, 0);
        loaded.forget(&a);
        let remaining = History::decode(&loaded.encode());
        assert_eq!(remaining.paths, vec![b.path.clone()]);
        assert_eq!(*remaining.ranks, vec![(b.path.clone(), 1)]);
        loaded.clear();
        assert!(loaded.encode().is_empty());
    }

    #[test]
    fn files_folders_reveals_and_unindexed_paths_never_become_launchers() {
        let mut h = History::default();
        assert!(!h.record(&item("report.pdf", Kind::File), false, true));
        assert!(!h.record(&item("docs", Kind::Folder), false, true));
        assert!(!h.record(&item("Notepad", Kind::App), true, true));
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
            h.record(&item(&n.to_string(), Kind::App), false, true);
        }
        assert_eq!(h.paths.len(), LIMIT);
        assert!(h.paths[0].ends_with("19"));
    }
}
