//! The search contract has no GUI, Windows, or filesystem dependencies.
use std::{
    collections::{BinaryHeap, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    App,
    Folder,
    File,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Item {
    pub title: String,
    pub path: PathBuf,
    pub kind: Kind,
}

#[derive(Default, Clone)]
pub struct Index {
    names: HashMap<String, Vec<Arc<Item>>>,
    pub apps: HashMap<PathBuf, Arc<Item>>,
    pub count: usize,
    pub skipped: usize,
}

impl Index {
    pub fn add(&mut self, item: Item) {
        let item = Arc::new(item);
        if item.kind == Kind::App {
            self.apps.insert(item.path.clone(), item.clone());
        }
        self.names
            .entry(item.title.to_lowercase())
            .or_default()
            .push(item);
        self.count += 1;
    }

    // Order by relevance first. Path is a stable final tie-break, independent of scan order.
    pub fn search(&self, query: &Query) -> Results {
        if query.text.is_empty() {
            return Results::default();
        }
        // Broad text searches are suggestions. Wildcards request a complete listing.
        let limit = if query.text.contains(['*', '?']) {
            usize::MAX
        } else {
            50
        };
        let mut best = BinaryHeap::new();
        let mut total = 0;
        for (name, items) in &self.names {
            let Some(quality) = query.quality(name) else {
                continue;
            };
            for item in items {
                if query.kind.is_some_and(|k| k != item.kind)
                    || (quality == Quality::Initials && item.kind != Kind::App)
                {
                    continue;
                }
                total += 1;
                let key = (
                    quality,
                    item.kind != Kind::App,
                    name.len(),
                    item.path.components().count(),
                    name.as_str(),
                    item.path.as_path(),
                );
                let candidate = Ranked { key, item };
                if best.len() < limit {
                    best.push(candidate);
                } else if let Some(mut worst) = best.peek_mut()
                    && candidate < *worst
                {
                    *worst = candidate;
                }
            }
        }
        Results {
            total,
            items: best
                .into_sorted_vec()
                .into_iter()
                .map(|r| r.item.clone())
                .collect(),
        }
    }
}

#[derive(Default, Debug)]
pub struct Results {
    pub items: Vec<Arc<Item>>,
    pub total: usize,
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct Ranked<'a> {
    key: (Quality, bool, usize, usize, &'a str, &'a Path),
    item: &'a Arc<Item>,
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
enum Quality {
    Exact,
    Prefix,
    Word,
    Contains,
    Initials,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Query {
    pub text: String,
    pub kind: Option<Kind>,
}

impl Query {
    pub fn parse(input: &str, filter: Option<Kind>) -> Self {
        let mut text = input.trim().trim_matches('"').trim().to_lowercase();
        // An extension pattern in All targets files, even if a folder has the same suffix.
        let kind = filter.or_else(|| text.starts_with("*.").then_some(Kind::File));
        if kind == Some(Kind::App)
            && !text.contains(['*', '?'])
            && let Some(stem) = text.strip_suffix(".exe")
            && !stem.is_empty()
        {
            text = stem.to_owned();
        }
        Self { text, kind }
    }

    fn quality(&self, name: &str) -> Option<Quality> {
        let q = self.text.as_str();
        if let Some(suffix) = q.strip_prefix('*')
            && !suffix.contains(['*', '?'])
        {
            return name.ends_with(suffix).then_some(Quality::Exact);
        }
        if q.contains(['*', '?']) {
            return wildcard(q, name).then_some(Quality::Exact);
        }
        if q == name {
            return Some(Quality::Exact);
        }
        if name.starts_with(q) {
            return Some(Quality::Prefix);
        }
        if name.contains(q) {
            let word = name
                .match_indices(q)
                .any(|(pos, _)| name[..pos].ends_with(|c: char| !c.is_alphanumeric()));
            return Some(if word {
                Quality::Word
            } else {
                Quality::Contains
            });
        }
        if self.kind.is_some_and(|kind| kind != Kind::App)
            || !name.contains(|c: char| !c.is_alphanumeric())
        {
            return None;
        }
        let words = name
            .split(|c: char| !c.is_alphanumeric())
            .filter_map(|w| w.chars().next());
        (q.chars().count() > 1 && words.eq(q.chars())).then_some(Quality::Initials)
    }
}

// Remember the last star and extend it one Unicode scalar at a time on mismatch.
fn wildcard(mut pattern: &str, mut name: &str) -> bool {
    let mut retry = None;
    while let Some(c) = name.chars().next() {
        match pattern.chars().next() {
            Some('*') => {
                pattern = &pattern[1..];
                retry = Some((pattern, name));
            }
            Some(p) if p == '?' || p == c => {
                pattern = &pattern[p.len_utf8()..];
                name = &name[c.len_utf8()..];
            }
            _ => {
                let Some((tail, start)) = retry else {
                    return false;
                };
                let Some(next) = start.chars().next() else {
                    return false;
                };
                name = &start[next.len_utf8()..];
                pattern = tail;
                retry = Some((tail, name));
            }
        }
    }
    pattern.trim_matches('*').is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(entries: &[(&str, Kind)]) -> Index {
        let mut ix = Index::default();
        for &(path, kind) in entries {
            let path = PathBuf::from(path);
            let title = path.file_name().unwrap().to_string_lossy().into_owned();
            ix.add(Item { title, kind, path });
        }
        ix
    }

    #[test]
    fn no_suggestions_for_blank_queries() {
        let ix = index(&[("Calculator", Kind::App), ("report", Kind::File)]);
        for input in ["", " ", "\"\""] {
            for filter in [None, Some(Kind::App), Some(Kind::File)] {
                assert_eq!(ix.search(&Query::parse(input, filter)).total, 0);
            }
        }
    }

    #[test]
    fn exact_before_prefix_before_word_before_substring() {
        let ix = index(&[
            ("xnotes", Kind::File),
            ("my notes", Kind::File),
            ("notebook", Kind::Folder),
            ("Note", Kind::App),
        ]);
        let hits = ix.search(&Query::parse(" NOTE", None));
        let titles: Vec<_> = hits.items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Note", "notebook", "my notes", "xnotes"]);
    }

    #[test]
    fn identical_names_retain_paths_and_prefer_shallow() {
        let ix = index(&[("a/b/one.txt", Kind::File), ("c/one.txt", Kind::File)]);
        assert_eq!(ix.names.len(), 1);
        let q = Query::parse("one", None);
        let hits = ix.search(&q);
        assert_eq!(hits.total, 2);
        assert_eq!(hits.items.len(), 2);
        assert_eq!(hits.items[0].path, Path::new("c/one.txt"));
        assert_eq!(hits.items[1].path, Path::new("a/b/one.txt"));
    }

    #[test]
    fn plain_names_launch_apps_and_command_words_are_literal() {
        let ix = index(&[
            ("Notepad", Kind::App),
            ("notepad", Kind::Folder),
            ("notepad.txt", Kind::File),
            ("Open Office", Kind::App),
            ("Search Results.pdf", Kind::File),
        ]);
        for (input, expected) in [
            ("notepad", "Notepad"),
            ("open office", "Open Office"),
            ("search results", "Search Results.pdf"),
        ] {
            assert_eq!(
                ix.search(&Query::parse(input, None)).items[0].title,
                expected
            );
        }
    }

    #[test]
    fn wildcard_returns_every_pdf_including_duplicate_names_and_mixed_case() {
        let mut ix = index(&[
            ("fake.pdf", Kind::Folder),
            ("not.pdf.exe", Kind::File),
            ("Book.PDF", Kind::File),
        ]);
        for n in 0..180 {
            ix.add(Item {
                kind: Kind::File,
                title: "manual.pdf".into(),
                path: format!("dir{n}/manual.pdf").into(),
            });
        }
        let result = ix.search(&Query::parse("*.pdf", None));
        assert_eq!(result.total, 181);
        assert_eq!(result.items.len(), 181);
        assert!(result.items.iter().all(|hit| hit.kind == Kind::File));
    }

    #[test]
    fn app_initials_and_exe_alias_only_select_app_targets() {
        let ix = index(&[
            ("Visual Studio Code", Kind::App),
            ("Version Status Copy", Kind::File),
            ("code.exe", Kind::File),
        ]);
        for query in ["vsc", "code.exe", "visual studio"] {
            let hits = ix.search(&Query::parse(query, Some(Kind::App)));
            assert_eq!(hits.items.len(), 1);
            assert_eq!(hits.items[0].kind, Kind::App);
        }
    }

    #[test]
    fn wildcard_is_anchored_unicode_aware_and_case_insensitive() {
        let ix = index(&[
            ("Café.PDF", Kind::File),
            ("cafés.pdf", Kind::File),
            ("café.pdf.exe", Kind::File),
            ("café.pdf", Kind::Folder),
        ]);
        let hits = ix.search(&Query::parse("C*f?.pdf", Some(Kind::File)));
        assert_eq!(hits.total, 1);
        assert_eq!(hits.items[0].title, "Café.PDF");
        assert!(wildcard("*aa*b?c*", "aaaab中cx"));
        assert!(!wildcard("??", "é"));
    }

    #[test]
    fn large_index_keeps_late_exact_match_and_bounds_output() {
        let mut ix = Index::default();
        for i in 0..100_000 {
            let title = if i == 99_999 {
                "report".into()
            } else {
                format!("report-{i}.pdf")
            };
            ix.add(Item {
                path: PathBuf::from(&title),
                title,
                kind: Kind::File,
            });
        }
        let start = std::time::Instant::now();
        let hits = ix.search(&Query::parse("report", None));
        println!("100,000 matching names, top 50 in {:?}", start.elapsed());
        assert_eq!(hits.total, 100_000);
        assert_eq!(hits.items.len(), 50);
        assert_eq!(hits.items[0].title, "report");
    }
}
