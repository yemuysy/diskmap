//! A one-shot, cancellable, metadata-only directory scan. No global index.
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    ffi::OsString,
    io,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Dir;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::Dir;

pub const PAGE: usize = 100;
const DEPTH: usize = 96;
const NODES: usize = 300_000;
const NAMES: usize = 24 * 1024 * 1024;
type Id = u128;

struct Entry {
    name: OsString,
    id: Id,
    dir: bool,
    logical: u64,
    allocated: u64,
}
enum Next {
    Item(Entry),
    Skipped,
    Unreadable,
}

#[derive(Debug, Default, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Stats {
    pub entries: u64,
    pub files: u64,
    pub folders: u64,
    pub duplicates: u64,
    pub skipped: u64,
    pub errors: u64,
    pub deep: u64,
    pub limited: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    Root,
    Overflow,
    InvalidPage,
}
impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Root => "root",
            Self::Overflow => "overflow",
            Self::InvalidPage => "invalidPage",
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Metric {
    Logical,
    Allocated,
}

#[derive(Default)]
struct Node {
    name: Box<str>,
    parent: u32,
    logical: u64,
    allocated: u64,
    dir: bool,
    partial: bool,
    children: Vec<u32>,
}
impl Node {
    fn key(&self, m: Metric) -> u64 {
        match m {
            Metric::Allocated => self.allocated,
            Metric::Logical => self.logical,
        }
    }
}

#[derive(Serialize)]
pub struct Row {
    pub id: u32,
    pub parent: u32,
    pub name: String,
    pub directory: bool,
    pub logical: String,
    pub allocated: String,
    pub partial: bool,
}
#[derive(Serialize)]
pub struct Page {
    pub stats: Stats,
    pub current: Row,
    pub rows: Vec<Row>,
    pub total: usize,
    pub offset: usize,
}

pub struct Analysis {
    nodes: Vec<Node>,
    pub stats: Stats,
}
impl Analysis {
    pub fn sizes(&self) -> (u64, u64) {
        (self.nodes[0].logical, self.nodes[0].allocated)
    }

    fn row(&self, id: u32, full: bool) -> Row {
        let n = &self.nodes[id as usize];
        let name = if full {
            let mut parts = Vec::new();
            let mut i = id;
            loop {
                let node = &self.nodes[i as usize];
                parts.push(node.name.as_ref());
                if i == 0 {
                    break;
                }
                i = node.parent;
            }
            parts.reverse();
            parts
                .iter()
                .collect::<std::path::PathBuf>()
                .to_string_lossy()
                .into_owned()
        } else {
            n.name.to_string()
        };
        // Decimal strings keep byte counts precise across the JS boundary.
        Row {
            id,
            parent: n.parent,
            name,
            directory: n.dir,
            logical: n.logical.to_string(),
            allocated: n.allocated.to_string(),
            partial: n.partial,
        }
    }

    /// Directory children or all files under the selected root. Sorting uses
    /// an ephemeral ID buffer, returning at most one page of names to the UI.
    pub fn page(
        &self,
        id: u32,
        largest: bool,
        metric: Metric,
        offset: usize,
    ) -> Result<Page, Error> {
        let id = if largest { 0 } else { id };
        let n = self
            .nodes
            .get(id as usize)
            .filter(|n| n.dir)
            .ok_or(Error::InvalidPage)?;
        let mut ids: Vec<u32> = if largest {
            self.nodes
                .iter()
                .enumerate()
                .filter(|(_, v)| !v.dir)
                .map(|(i, _)| i as u32)
                .collect()
        } else {
            n.children.clone()
        };
        let total = ids.len();
        if offset > 0 && offset >= total {
            return Err(Error::InvalidPage);
        }
        let compare = |a: &u32, b: &u32| {
            let (l, r) = (&self.nodes[*a as usize], &self.nodes[*b as usize]);
            r.key(metric)
                .cmp(&l.key(metric))
                .then_with(|| l.name.cmp(&r.name))
                .then(a.cmp(b))
        };
        if offset > 0 {
            ids.select_nth_unstable_by(offset, compare);
        }
        let tail = &mut ids[offset..];
        if tail.len() > PAGE {
            tail.select_nth_unstable_by(PAGE, compare);
        }
        let end = tail.len().min(PAGE);
        tail[..end].sort_unstable_by(compare);
        let rows = tail[..end].iter().map(|&i| self.row(i, largest)).collect();
        Ok(Page {
            stats: self.stats,
            current: self.row(id, true),
            rows,
            total,
            offset,
        })
    }
}

struct Scan<'a> {
    output: Analysis,
    seen: HashSet<Id>,
    name_bytes: usize,
    max_nodes: usize,
    max_names: usize,
    cancel: &'a AtomicBool,
    update: &'a mut dyn FnMut(Stats),
    last: Instant,
}
impl Scan<'_> {
    fn issue(&mut self, id: u32) {
        self.output.stats.errors += 1;
        self.output.nodes[id as usize].partial = true;
    }

    fn visit(&mut self, mut dir: Dir, parent: u32, depth: usize) -> Result<(), Error> {
        loop {
            if self.cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if self.output.stats.limited {
                break;
            }
            if self.last.elapsed() >= Duration::from_millis(100) {
                (self.update)(self.output.stats);
                self.last = Instant::now();
                if self.cancel.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
            }
            let next = match dir.next() {
                Ok(Some(v)) => v,
                Ok(None) => break,
                Err(_) => {
                    if parent == 0 && self.output.stats.entries == 0 {
                        return Err(Error::Root);
                    }
                    self.issue(parent);
                    break;
                }
            };
            let stats = &mut self.output.stats;
            stats.entries += 1;
            let entry = match next {
                Next::Skipped => {
                    stats.skipped += 1;
                    continue;
                }
                Next::Unreadable => {
                    self.issue(parent);
                    continue;
                }
                Next::Item(v) => v,
            };
            if entry.dir && depth >= DEPTH {
                stats.deep += 1;
                self.output.nodes[parent as usize].partial = true;
                continue;
            }
            if self.seen.contains(&entry.id) {
                stats.duplicates += 1;
                continue;
            }
            let name = entry.name.to_string_lossy();
            if self.output.nodes.len() >= self.max_nodes
                || self.name_bytes + name.len() > self.max_names
            {
                stats.limited = true;
                self.output.nodes[parent as usize].partial = true;
                break;
            }
            self.name_bytes += name.len();
            let id = self.output.nodes.len() as u32;
            self.output.nodes.push(Node {
                name: name.into_owned().into_boxed_str(),
                parent,
                dir: entry.dir,
                logical: entry.logical,
                allocated: entry.allocated,
                ..Default::default()
            });
            self.output.nodes[parent as usize].children.push(id);
            if entry.dir {
                stats.folders += 1;
                match dir.child(&entry) {
                    Ok(child) => {
                        self.seen.insert(entry.id);
                        self.visit(child, id, depth + 1)?
                    }
                    Err(_) => self.issue(id),
                }
            } else {
                self.seen.insert(entry.id);
                stats.files += 1;
            }
            let (left, right) = self.output.nodes.split_at_mut(id as usize);
            let p = &mut left[parent as usize];
            let n = &right[0];
            p.logical = p.logical.checked_add(n.logical).ok_or(Error::Overflow)?;
            p.allocated = p
                .allocated
                .checked_add(n.allocated)
                .ok_or(Error::Overflow)?;
            p.partial |= n.partial;
        }
        Ok(())
    }
}

/// Requires a caller-selected absolute local directory. Cancellation never
/// publishes a partial snapshot. Counters exclude the selected root.
pub fn scan(
    root: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(Stats),
) -> Result<Analysis, Error> {
    with_limits(root, cancel, progress, NODES, NAMES)
}

fn with_limits(
    root: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Stats),
    max_nodes: usize,
    max_names: usize,
) -> Result<Analysis, Error> {
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    if !root.is_absolute() {
        return Err(Error::Root);
    }
    let dir = Dir::root(root).map_err(|_| Error::Root)?;
    let mut s = Scan {
        seen: HashSet::from([dir.id]),
        output: Analysis {
            nodes: vec![Node {
                name: root.to_string_lossy().into_owned().into_boxed_str(),
                dir: true,
                ..Default::default()
            }],
            stats: Stats::default(),
        },
        cancel,
        update: &mut progress,
        last: Instant::now(),
        name_bytes: 0,
        max_nodes,
        max_names,
    };
    (s.update)(s.output.stats);
    s.visit(dir, 0, 0)?;
    (s.update)(s.output.stats);
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(s.output)
    }
}
fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caps_return_visible_partial_results() {
        #[cfg(target_os = "macos")]
        let root = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        #[cfg(not(target_os = "macos"))]
        let root = tempfile::tempdir().unwrap();
        for name in ["aa", "ab", "ac"] {
            std::fs::write(root.path().join(name), b"1234").unwrap()
        }
        for (count, bytes) in [(3, 100), (10, 4)] {
            let mut updates = vec![];
            let result = with_limits(
                root.path(),
                &AtomicBool::new(false),
                |s| updates.push(s),
                count,
                bytes,
            )
            .unwrap();
            assert_eq!(result.sizes().0, 8);
            assert_eq!(updates[0].entries, 0);
            assert_eq!(*updates.last().unwrap(), result.stats);
            assert!(result.stats.limited);
            assert!(
                result
                    .page(0, false, Metric::Logical, 0)
                    .unwrap()
                    .current
                    .partial
            );
        }
    }
}
