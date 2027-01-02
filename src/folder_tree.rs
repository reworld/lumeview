use crate::folder::natural_cmp;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

const MAX_TREE_DEPTH: usize = 16;
const MAX_VISIBLE_ROWS: usize = 2000;
const MAX_SUBDIR_PROBE_ENTRIES: usize = 256;

/// Sort mode for the sidebar folder tree list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FolderSortBy {
    #[default]
    Name,
    Modified,
}

/// Metadata for a single lazy-loaded subdirectory entry.
#[derive(Debug, Clone)]
pub struct FolderNode {
    pub path: PathBuf,
    pub name: String,
    pub name_lower: String,
    pub modified: Option<SystemTime>,
    pub has_subdirs: bool,
}

/// Flattened row ready for direct rendering in the sidebar tree.
#[derive(Debug, Clone)]
pub struct FlatFolderRow {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub expanded: bool,
    pub has_subdirs: bool,
    pub is_drive: bool,
}

/// Lazy, memory-bounded directory tree state for sidebar browsing.
#[derive(Debug)]
pub struct FolderTreeState {
    /// Active tree root. `None` displays the top-level drives/computer list.
    pub root: Option<PathBuf>,
    pub drives: Vec<PathBuf>,
    pub expanded: HashSet<PathBuf>,
    pub sort_by: FolderSortBy,
    pub sort_desc: bool,
    children_cache: HashMap<PathBuf, Vec<FolderNode>>,
    has_subdirs_cache: HashMap<PathBuf, bool>,
    /// Directories currently being enumerated on a background worker thread.
    loading_dirs: HashSet<PathBuf>,
    /// Monotonic generation bumped on `refresh()` so stale background scans are discarded.
    generation: u64,
    /// Cached visible rows wrapped in `Arc` for O(1) virtualized list sharing across drag frames.
    cached_rows: Arc<Vec<FlatFolderRow>>,
    rows_dirty: bool,
    /// True whenever expanded nodes may require background directory enumeration.
    pub pending_loads_dirty: bool,
}

impl Default for FolderTreeState {
    fn default() -> Self {
        Self::new()
    }
}

impl FolderTreeState {
    pub fn new() -> Self {
        let drives = list_available_drives();
        Self {
            root: None,
            drives,
            expanded: HashSet::new(),
            sort_by: FolderSortBy::Name,
            sort_desc: false,
            children_cache: HashMap::new(),
            has_subdirs_cache: HashMap::new(),
            loading_dirs: HashSet::new(),
            generation: 0,
            cached_rows: Arc::new(Vec::new()),
            rows_dirty: true,
            pending_loads_dirty: true,
        }
    }

    /// Applies folder sort order and re-sorts all cached directory listings in place (zero disk I/O).
    pub fn set_sort(&mut self, sort_by: FolderSortBy, sort_desc: bool) {
        if self.sort_by == sort_by && self.sort_desc == sort_desc {
            return;
        }
        self.sort_by = sort_by;
        self.sort_desc = sort_desc;
        for list in self.children_cache.values_mut() {
            sort_folder_nodes(list, sort_by, sort_desc);
        }
        self.rows_dirty = true;
    }

    /// Sets a new root directory and expands it so immediate subfolders appear right away.
    /// Performs zero blocking filesystem enumeration; callers trigger `take_pending_loads()`
    /// to populate children asynchronously on a background worker.
    pub fn set_root(&mut self, dir: PathBuf) {
        let changed = self.root.as_deref() != Some(dir.as_path());
        self.root = Some(dir.clone());
        if changed {
            self.generation = self.generation.wrapping_add(1);
            self.children_cache.remove(&dir);
            self.loading_dirs.clear();
        }
        self.expanded.insert(dir);
        self.rows_dirty = true;
        self.pending_loads_dirty = true;
    }

    /// Moves the tree root up one level, or to the drives list when already at a drive root.
    /// Keeps the previous root expanded if desired or visible as a direct child.
    pub fn go_up(&mut self) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.generation = self.generation.wrapping_add(1);
        self.loading_dirs.clear();
        if let Some(parent) = root.parent().filter(|p| !p.as_os_str().is_empty()) {
            let parent_buf = parent.to_path_buf();
            self.root = Some(parent_buf.clone());
            self.children_cache.remove(&parent_buf);
            self.expanded.insert(parent_buf);
            self.expanded.insert(root);
        } else {
            self.root = None;
            self.drives = list_available_drives();
        }
        self.rows_dirty = true;
        self.pending_loads_dirty = true;
    }

    /// Keeps the current root when `dir` is already inside it, expanding all ancestors
    /// so `dir` is visible; otherwise re-roots the tree at `dir`.
    pub fn sync_to_dir(&mut self, dir: &Path) {
        let under_root = match &self.root {
            Some(root) => dir.starts_with(root),
            None => self.drives.iter().any(|d| dir.starts_with(d)),
        };
        if !under_root {
            self.set_root(dir.to_path_buf());
            return;
        }
        self.ensure_ancestors_expanded(dir);
    }

    /// Expands all ancestor directories of `dir` within the active root (or drive list).
    pub fn ensure_ancestors_expanded(&mut self, dir: &Path) {
        let stop_at = self.root.as_deref();
        let mut cur = dir.parent();
        let mut changed = false;
        while let Some(ancestor) = cur {
            if let Some(root) = stop_at
                && !ancestor.starts_with(root)
            {
                break;
            }
            if self.expanded.insert(ancestor.to_path_buf()) {
                changed = true;
            }
            if Some(ancestor) == stop_at {
                break;
            }
            cur = ancestor.parent();
        }
        if changed {
            self.rows_dirty = true;
            self.pending_loads_dirty = true;
        }
    }

    /// Toggles expansion of `path` without blocking on disk I/O.
    /// Call `take_pending_loads()` to enumerate uncached children asynchronously.
    pub fn toggle_expand(&mut self, path: &Path) -> bool {
        let now_expanded = if self.expanded.contains(path) {
            self.expanded.remove(path);
            false
        } else {
            self.expanded.insert(path.to_path_buf());
            self.pending_loads_dirty = true;
            true
        };
        self.rows_dirty = true;
        now_expanded
    }

    /// Clears cached listings and marks expanded nodes for fresh background enumeration
    /// (performs zero blocking `is_dir()` disk I/O on the UI thread).
    pub fn refresh(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.drives = list_available_drives();
        self.children_cache.clear();
        self.has_subdirs_cache.clear();
        self.loading_dirs.clear();
        if let Some(root) = self.root.clone() {
            self.expanded.insert(root);
        }
        self.rows_dirty = true;
        self.pending_loads_dirty = true;
    }

    /// Display label for the current tree root header.
    pub fn root_label(&self) -> String {
        match &self.root {
            None => crate::i18n::tr("此电脑", "This PC").to_string(),
            Some(path) => folder_display_name(path),
        }
    }

    /// Returns the cached number of immediate subfolders under `dir` (zero blocking disk I/O).
    pub fn immediate_subdir_count(&self, dir: &Path) -> usize {
        self.children_cache.get(dir).map_or(0, Vec::len)
    }

    /// Collects expanded visible directories whose children are not cached or already loading,
    /// marking them in-flight and returning `(generation, dirs)` for background enumeration.
    /// Uses zero-clone reference traversal and short-circuits in O(1) when `!pending_loads_dirty`.
    pub fn take_pending_loads(&mut self) -> (u64, Vec<PathBuf>) {
        if !self.pending_loads_dirty {
            return (self.generation, Vec::new());
        }
        self.pending_loads_dirty = false;
        let mut pending = Vec::new();
        match &self.root {
            Some(root) => self.collect_pending_ref(root, 0, &mut pending),
            None => {
                for drive in &self.drives {
                    self.collect_pending_ref(drive, 0, &mut pending);
                }
            }
        }
        for p in &pending {
            self.loading_dirs.insert(p.clone());
        }
        (self.generation, pending)
    }

    fn collect_pending_ref(&self, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth > MAX_TREE_DEPTH || !self.expanded.contains(dir) {
            return;
        }
        if let Some(children) = self.children_cache.get(dir) {
            for child in children {
                if self.expanded.contains(&child.path) {
                    self.collect_pending_ref(&child.path, depth + 1, out);
                }
            }
        } else if !self.loading_dirs.contains(dir) {
            out.push(dir.to_path_buf());
        }
    }

    /// Applies asynchronously enumerated children for `dir`, discarding stale generations
    /// and pruning any deleted descendants from `self.expanded` without blocking the UI thread.
    pub fn apply_loaded_children(
        &mut self,
        gen_id: u64,
        dir: PathBuf,
        mut children: Vec<FolderNode>,
    ) -> bool {
        if gen_id != self.generation {
            return false;
        }
        self.loading_dirs.remove(&dir);
        sort_folder_nodes(&mut children, self.sort_by, self.sort_desc);
        let live_children: HashSet<&Path> = children.iter().map(|c| c.path.as_path()).collect();
        self.expanded.retain(|p| {
            if p.as_path() == dir.as_path() {
                return true;
            }
            if let Ok(rel) = p.strip_prefix(&dir)
                && let Some(first) = rel.components().next()
            {
                let immediate = dir.join(first.as_os_str());
                return live_children.contains(immediate.as_path());
            }
            true
        });
        self.has_subdirs_cache
            .insert(dir.clone(), !children.is_empty());
        let has_expanded_child = children.iter().any(|c| self.expanded.contains(&c.path));
        self.children_cache.insert(dir, children);
        self.rows_dirty = true;
        if has_expanded_child {
            self.pending_loads_dirty = true;
        }
        true
    }

    /// Synchronously flushes all pending loads (test helper only).
    #[cfg(test)]
    pub fn load_pending_sync(&mut self) {
        loop {
            let (gen_id, pending) = self.take_pending_loads();
            if pending.is_empty() {
                break;
            }
            for dir in pending {
                let children = list_subdirectories(&dir);
                self.apply_loaded_children(gen_id, dir, children);
            }
        }
    }

    /// Returns a slice of flattened visible rows, flushing pending loads synchronously in tests.
    #[cfg(test)]
    pub fn visible_rows(&mut self) -> &[FlatFolderRow] {
        self.load_pending_sync();
        if self.rows_dirty {
            self.rebuild_rows();
        }
        self.cached_rows.as_slice()
    }

    /// Returns a cheaply clonable `Arc` snapshot of flattened visible rows (strictly zero disk I/O).
    pub fn visible_rows_arc(&mut self) -> Arc<Vec<FlatFolderRow>> {
        if self.rows_dirty {
            self.rebuild_rows();
        }
        Arc::clone(&self.cached_rows)
    }

    fn rebuild_rows(&mut self) {
        let mut out = Vec::new();
        let top_paths: Vec<(PathBuf, bool)> = match &self.root {
            Some(root) => vec![(root.clone(), is_drive_root(root))],
            None => self.drives.iter().cloned().map(|d| (d, true)).collect(),
        };

        for (path, is_drive) in top_paths {
            if out.len() >= MAX_VISIBLE_ROWS {
                break;
            }
            let expanded = self.expanded.contains(&path);
            let has_subdirs = if let Some(children) = self.children_cache.get(&path) {
                !children.is_empty()
            } else if let Some(&cached) = self.has_subdirs_cache.get(&path) {
                cached
            } else {
                // Optimistically show disclosure arrow until background load resolves.
                true
            };
            out.push(FlatFolderRow {
                name: folder_display_name(&path),
                expanded,
                has_subdirs,
                is_drive,
                depth: 0,
                path: path.clone(),
            });
            if expanded {
                self.push_children(&path, 1, &mut out);
            }
        }

        self.cached_rows = Arc::new(out);
        self.rows_dirty = false;
    }

    fn push_children(&self, parent: &Path, depth: usize, out: &mut Vec<FlatFolderRow>) {
        if depth > MAX_TREE_DEPTH || out.len() >= MAX_VISIBLE_ROWS {
            return;
        }
        let Some(children) = self.children_cache.get(parent) else {
            return;
        };
        for child in children {
            if out.len() >= MAX_VISIBLE_ROWS {
                break;
            }
            let expanded = self.expanded.contains(&child.path);
            let has_subdirs = self
                .children_cache
                .get(&child.path)
                .map_or(child.has_subdirs, |c| !c.is_empty());
            out.push(FlatFolderRow {
                path: child.path.clone(),
                name: child.name.clone(),
                depth,
                expanded,
                has_subdirs,
                is_drive: false,
            });
            if expanded && has_subdirs {
                self.push_children(&child.path, depth + 1, out);
            }
        }
    }
}

pub fn folder_display_name(path: &Path) -> String {
    if let Some(name) = path.file_name().and_then(|s| s.to_str())
        && !name.is_empty()
    {
        return name.to_string();
    }
    let raw = path.to_string_lossy();
    let trimmed = raw.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        raw.into_owned()
    } else {
        trimmed.to_string()
    }
}

fn is_drive_root(path: &Path) -> bool {
    path.parent().is_none()
}

fn should_skip_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "$recycle.bin" | "system volume information" | "recovery" | "$winreagent"
    )
}

#[cfg(windows)]
fn is_hidden_system_dir(meta: &fs::Metadata, name: &str) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    if should_skip_dir(name) {
        return true;
    }
    let attrs = meta.file_attributes();
    (attrs & FILE_ATTRIBUTE_SYSTEM) != 0
        || ((attrs & FILE_ATTRIBUTE_HIDDEN) != 0 && name.starts_with('$'))
}

#[cfg(not(windows))]
fn is_hidden_system_dir(_meta: &fs::Metadata, name: &str) -> bool {
    should_skip_dir(name)
}

/// Checks quickly whether `dir` has at least one visible subdirectory.
/// Caps entry inspection at `MAX_SUBDIR_PROBE_ENTRIES` so massive leaf photo folders (tens of
/// thousands of files) never stall enumeration; if the cap is reached, returns `true`
/// optimistically and resolves accurately if the user expands it.
fn dir_has_subdirs(dir: &Path) -> bool {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return false;
    };
    for (scanned, entry) in read_dir.flatten().enumerate() {
        if scanned >= MAX_SUBDIR_PROBE_ENTRIES {
            return true;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if should_skip_dir(&name_str) {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if is_hidden_system_dir(&meta, &name_str) {
                continue;
            }
            return true;
        }
    }
    false
}

/// Maximum direct subdirectories listed per expanded node (guards against WinSxS/huge NAS freezes).
const MAX_SUBDIR_LIST_ENTRIES: usize = 4096;
/// Maximum children eagerly probed with `dir_has_subdirs` per parent (prevents 5,000+ nested `read_dir` I/O storms).
const MAX_EAGER_SUBDIR_PROBES: usize = 32;

/// Lists direct subdirectories of `dir`, naturally sorted by name.
pub fn list_subdirectories(dir: &Path) -> Vec<FolderNode> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut nodes = Vec::new();
    for entry in read_dir.flatten() {
        if nodes.len() >= MAX_SUBDIR_LIST_ENTRIES {
            break;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if should_skip_dir(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if is_hidden_system_dir(&meta, &name) {
            continue;
        }
        let path = entry.path();
        // Eagerly probe only for compact folders; for large directories optimistically show the
        // disclosure chevron and resolve lazily on expand (avoids thousands of nested opens).
        let has_subdirs = if nodes.len() < MAX_EAGER_SUBDIR_PROBES {
            dir_has_subdirs(&path)
        } else {
            true
        };
        let name_lower = name.to_lowercase();
        let modified = meta.modified().ok();
        nodes.push(FolderNode {
            path,
            name,
            name_lower,
            modified,
            has_subdirs,
        });
    }
    sort_folder_nodes(&mut nodes, FolderSortBy::Name, false);
    nodes
}

pub fn sort_folder_nodes(nodes: &mut [FolderNode], sort_by: FolderSortBy, desc: bool) {
    nodes.sort_unstable_by(|a, b| {
        let ord = match sort_by {
            FolderSortBy::Name => natural_cmp(&a.name_lower, &b.name_lower),
            FolderSortBy::Modified => a
                .modified
                .cmp(&b.modified)
                .then_with(|| natural_cmp(&a.name_lower, &b.name_lower)),
        };
        if desc { ord.reverse() } else { ord }
    });
}

/// Enumerates mounted drive letters quickly without probing unmounted floppy drives.
#[cfg(windows)]
pub fn list_available_drives() -> Vec<PathBuf> {
    unsafe extern "system" {
        fn GetLogicalDrives() -> u32;
    }
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();
    for i in 0..26u32 {
        if (mask & (1 << i)) != 0 {
            let letter = (b'A' + i as u8) as char;
            drives.push(PathBuf::from(format!("{letter}:\\")));
        }
    }
    drives
}

#[cfg(not(windows))]
pub fn list_available_drives() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn make_temp_tree() -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lumeview-folder-tree-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("25宏村").join("day2")).unwrap();
        fs::create_dir_all(root.join("24曲院风荷")).unwrap();
        fs::create_dir_all(root.join("img10")).unwrap();
        fs::create_dir_all(root.join("img2")).unwrap();
        fs::create_dir_all(root.join("$RECYCLE.BIN")).unwrap();
        fs::write(root.join("ignore.txt"), b"not a dir").unwrap();
        root
    }

    #[test]
    fn list_subdirectories_sorts_naturally_and_skips_system_dirs() {
        let root = make_temp_tree();
        let subs = list_subdirectories(&root);
        let names: Vec<_> = subs.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, vec!["24曲院风荷", "25宏村", "img2", "img10"]);
        assert!(subs[1].has_subdirs);
        assert!(!subs[0].has_subdirs);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tree_expand_collapse_and_sync_ancestors() {
        let root = make_temp_tree();
        let mut tree = FolderTreeState::new();
        tree.set_root(root.clone());

        // Root is auto-expanded; nested child `day2` is still collapsed.
        let rows = tree.visible_rows();
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].depth, 0);
        assert_eq!(rows[2].name, "25宏村");
        assert_eq!(rows[2].depth, 1);

        // Expand `25宏村` lazily reveals `day2`.
        let hongcun = root.join("25宏村");
        assert!(tree.toggle_expand(&hongcun));
        let rows = tree.visible_rows();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[3].name, "day2");
        assert_eq!(rows[3].depth, 2);

        // Collapsing hides `day2` again.
        assert!(!tree.toggle_expand(&hongcun));
        assert_eq!(tree.visible_rows().len(), 5);

        // Syncing to `day2` expands its parent `25宏村` while preserving root.
        tree.sync_to_dir(&hongcun.join("day2"));
        assert_eq!(tree.root.as_deref(), Some(root.as_path()));
        assert_eq!(tree.visible_rows().len(), 6);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tree_go_up_and_refresh_handle_parent_and_deleted_dirs() {
        let root = make_temp_tree();
        let child = root.join("25宏村");
        let mut tree = FolderTreeState::new();
        tree.set_root(child.clone());
        assert_eq!(tree.root.as_deref(), Some(child.as_path()));

        tree.go_up();
        assert_eq!(tree.root.as_deref(), Some(root.as_path()));
        assert!(tree.expanded.contains(&child));

        let _ = fs::remove_dir_all(&child);
        tree.refresh();
        assert_eq!(tree.visible_rows().len(), 4);
        assert!(!tree.expanded.contains(&child));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn available_drives_non_empty() {
        let drives = list_available_drives();
        assert!(!drives.is_empty());
    }

    #[test]
    fn sort_folder_nodes_handles_name_and_modified_orders() {
        use std::time::Duration;
        let t1 = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        let t2 = SystemTime::UNIX_EPOCH + Duration::from_secs(200);
        let t3 = SystemTime::UNIX_EPOCH + Duration::from_secs(300);
        let mut nodes = vec![
            FolderNode {
                path: PathBuf::from("a10"),
                name: "a10".into(),
                name_lower: "a10".into(),
                modified: Some(t1),
                has_subdirs: false,
            },
            FolderNode {
                path: PathBuf::from("a2"),
                name: "a2".into(),
                name_lower: "a2".into(),
                modified: Some(t3),
                has_subdirs: false,
            },
            FolderNode {
                path: PathBuf::from("b1"),
                name: "b1".into(),
                name_lower: "b1".into(),
                modified: Some(t2),
                has_subdirs: false,
            },
        ];

        sort_folder_nodes(&mut nodes, FolderSortBy::Name, false);
        assert_eq!(
            nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
            vec!["a2", "a10", "b1"]
        );

        sort_folder_nodes(&mut nodes, FolderSortBy::Name, true);
        assert_eq!(
            nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
            vec!["b1", "a10", "a2"]
        );

        sort_folder_nodes(&mut nodes, FolderSortBy::Modified, false);
        assert_eq!(
            nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
            vec!["a10", "b1", "a2"]
        );

        sort_folder_nodes(&mut nodes, FolderSortBy::Modified, true);
        assert_eq!(
            nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
            vec!["a2", "b1", "a10"]
        );
    }
}
