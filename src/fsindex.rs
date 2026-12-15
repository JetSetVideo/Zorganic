//! File-system index: storages → folders → files, as one flat arena.
//!
//! * `Tree` is an arena of `Node`s (`u32` ids, children as id lists). Folder
//!   sizes and file counts are aggregated incrementally up the parent chain.
//! * `Indexer` is a worker pool doing `read_dir` in parallel. The main thread
//!   remains the only writer of the tree: workers return raw listings and the
//!   main thread assigns ids and schedules the subfolders (breadth-first, so
//!   shallow levels appear within milliseconds; entered folders jump the queue).
//! * Storages: Home, iCloud Drive, every ~/Library/CloudStorage provider and
//!   external volumes under /Volumes.

use crate::theme::Rgb;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::UNIX_EPOCH;
use std::{fs, thread};

pub const ROOT: u32 = 0;
pub const MAX_NODES: usize = 400_000;

/// Folders listed but never descended into automatically (entering one
/// still scans it on demand).
const SKIP_DIRS: [&str; 12] = [
    "node_modules", ".git", "target", "Library", "__pycache__", ".venv", "venv", ".Trash", "DerivedData", ".cache", "Pods", ".build",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Category {
    Storage,
    Cloud,
    Folder,
    Code,
    Doc,
    Pdf,
    Image,
    Video,
    Audio,
    Archive,
    Sheet,
    App,
    Font,
    Model3d,
    Data,
    Other,
}

impl Category {
    pub const ALL: [Category; 16] = [
        Category::Storage,
        Category::Cloud,
        Category::Folder,
        Category::Code,
        Category::Doc,
        Category::Pdf,
        Category::Image,
        Category::Video,
        Category::Audio,
        Category::Archive,
        Category::Sheet,
        Category::App,
        Category::Font,
        Category::Model3d,
        Category::Data,
        Category::Other,
    ];

    pub fn icon(self) -> &'static str {
        match self {
            Category::Storage => "💽",
            Category::Cloud => "☁️",
            Category::Folder => "📁",
            Category::Code => "💻",
            Category::Doc => "📝",
            Category::Pdf => "📕",
            Category::Image => "🖼️",
            Category::Video => "🎬",
            Category::Audio => "🎵",
            Category::Archive => "📦",
            Category::Sheet => "📊",
            Category::App => "🧩",
            Category::Font => "🔤",
            Category::Model3d => "🧊",
            Category::Data => "🗄️",
            Category::Other => "📄",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Category::Storage => "storage",
            Category::Cloud => "cloud",
            Category::Folder => "folder",
            Category::Code => "code",
            Category::Doc => "document",
            Category::Pdf => "pdf",
            Category::Image => "image",
            Category::Video => "video",
            Category::Audio => "audio",
            Category::Archive => "archive",
            Category::Sheet => "sheet",
            Category::App => "app",
            Category::Font => "font",
            Category::Model3d => "3d",
            Category::Data => "data",
            Category::Other => "other",
        }
    }

    /// Type hue used for box faces, discs and spines.
    pub fn color(self) -> Rgb {
        Rgb::hex(match self {
            Category::Storage => 0x8C9BB0,
            Category::Cloud => 0x7DD3FC,
            Category::Folder => 0xE8B04B,
            Category::Code => 0x2DD4BF,
            Category::Doc => 0x93C5FD,
            Category::Pdf => 0xF87171,
            Category::Image => 0xC084FC,
            Category::Video => 0xF472B6,
            Category::Audio => 0x34D399,
            Category::Archive => 0xA8A29E,
            Category::Sheet => 0x4ADE80,
            Category::App => 0x60A5FA,
            Category::Font => 0xFDE68A,
            Category::Model3d => 0xFB923C,
            Category::Data => 0x38BDF8,
            Category::Other => 0x94A3B8,
        })
    }

    pub fn parse(s: &str) -> Option<Category> {
        let s = s.trim().to_ascii_lowercase();
        let s = s.strip_suffix('s').unwrap_or(&s);
        Category::ALL.into_iter().find(|c| c.name() == s || (s == "doc" && *c == Category::Doc) || (s == "dir" && *c == Category::Folder))
    }

    pub fn of_file(name: &str) -> Category {
        let Some((_, ext)) = name.rsplit_once('.') else { return Category::Other };
        let mut buf = [0u8; 12];
        if ext.len() > buf.len() || ext.is_empty() {
            return Category::Other;
        }
        for (d, s) in buf.iter_mut().zip(ext.bytes()) {
            *d = s.to_ascii_lowercase();
        }
        match std::str::from_utf8(&buf[..ext.len()]).unwrap_or("") {
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "hpp" | "cc" | "swift" | "go" | "java" | "kt" | "rb" | "php"
            | "sh" | "zsh" | "lua" | "cs" | "m" | "mm" | "vue" | "svelte" | "html" | "css" | "scss" | "glsl" | "wgsl" | "metal" | "sql"
            | "toml" | "yaml" | "yml" | "zig" | "dart" | "r" | "jl" | "ex" | "hs" => Category::Code,
            "md" | "txt" | "rtf" | "doc" | "docx" | "pages" | "odt" | "tex" | "org" | "rst" => Category::Doc,
            "pdf" | "epub" => Category::Pdf,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "tif" | "tiff" | "bmp" | "svg" | "psd" | "raw" | "cr2" | "nef" | "dng"
            | "fig" | "ico" | "exr" => Category::Image,
            "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "mxf" | "y4m" | "yuv" | "dv" | "prores" | "mpg" | "mpeg" => Category::Video,
            "mp3" | "wav" | "aif" | "aiff" | "flac" | "m4a" | "ogg" | "opus" | "aac" | "mid" | "midi" => Category::Audio,
            "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "dmg" | "iso" | "pkg" | "zst" => Category::Archive,
            "xls" | "xlsx" | "csv" | "tsv" | "numbers" | "ods" => Category::Sheet,
            "app" | "exe" | "bin" | "dylib" | "so" | "framework" | "toe" => Category::App,
            "ttf" | "otf" | "woff" | "woff2" => Category::Font,
            "obj" | "fbx" | "glb" | "gltf" | "blend" | "stl" | "usd" | "usdz" | "ply" | "3ds" | "c4d" => Category::Model3d,
            "json" | "xml" | "db" | "sqlite" | "parquet" | "pem" | "plist" | "log" | "lock" | "bak" | "npy" | "safetensors" | "ckpt" => {
                Category::Data
            }
            _ => Category::Other,
        }
    }

    pub fn is_text(self) -> bool {
        matches!(self, Category::Code | Category::Doc | Category::Data | Category::Sheet)
    }
}

#[derive(Debug, Clone)]
pub struct Node {
    pub name: Box<str>,
    pub parent: u32,
    pub children: Vec<u32>,
    /// File size, or aggregated subtree size for folders.
    pub size: u64,
    pub mtime: u64,
    /// 1 for files, descendant file count for folders.
    pub files: u32,
    pub cat: Category,
    pub is_dir: bool,
    pub scanned: bool,
    pub depth: u16,
}

#[derive(Debug, Clone)]
pub struct RawEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: u64,
}

pub struct Tree {
    pub nodes: Vec<Node>,
    roots: Vec<(u32, PathBuf)>,
    /// Bumped on every structural change; caches key off it.
    pub generation: u64,
}

impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}

impl Tree {
    pub fn new() -> Tree {
        let root = Node {
            name: "Storages".into(),
            parent: ROOT,
            children: Vec::new(),
            size: 0,
            mtime: 0,
            files: 0,
            cat: Category::Storage,
            is_dir: true,
            scanned: true,
            depth: 0,
        };
        Tree { nodes: vec![root], roots: Vec::new(), generation: 1 }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    pub fn node(&self, id: u32) -> &Node {
        &self.nodes[id as usize]
    }

    pub fn storages(&self) -> &[(u32, PathBuf)] {
        &self.roots
    }

    pub fn add_storage(&mut self, name: &str, path: PathBuf, cat: Category) -> u32 {
        let id = self.nodes.len() as u32;
        self.nodes.push(Node {
            name: name.into(),
            parent: ROOT,
            children: Vec::new(),
            size: 0,
            mtime: mtime_of(&path),
            files: 0,
            cat,
            is_dir: true,
            scanned: false,
            depth: 1,
        });
        self.nodes[0].children.push(id);
        self.roots.push((id, path));
        self.generation += 1;
        id
    }

    /// Absolute path of a node (None for the virtual root).
    pub fn path_of(&self, id: u32) -> Option<PathBuf> {
        let mut names = Vec::new();
        let mut cur = id;
        while self.nodes[cur as usize].depth > 1 {
            names.push(&*self.nodes[cur as usize].name);
            cur = self.nodes[cur as usize].parent;
        }
        let (_, base) = self.roots.iter().find(|(r, _)| *r == cur)?;
        let mut p = base.clone();
        for n in names.iter().rev() {
            p.push(n);
        }
        Some(p)
    }

    /// Resolve an absolute path to an indexed node, if it is indexed yet.
    pub fn find_path(&self, p: &Path) -> Option<u32> {
        let mut best: Option<(usize, u32, &Path)> = None;
        for (id, rp) in &self.roots {
            if let Ok(rest) = p.strip_prefix(rp) {
                let len = rp.as_os_str().len();
                if best.is_none_or(|(l, _, _)| len > l) {
                    best = Some((len, *id, rest));
                }
            }
        }
        let (_, mut cur, rest) = best?;
        for comp in rest.components() {
            let name = comp.as_os_str().to_str()?;
            cur = *self.nodes[cur as usize].children.iter().find(|&&c| &*self.nodes[c as usize].name == name)?;
        }
        Some(cur)
    }

    /// Attach a directory listing; returns the ids of new sub-folders.
    pub fn insert_children(&mut self, parent: u32, mut entries: Vec<RawEntry>) -> Vec<u32> {
        let p = parent as usize;
        if self.nodes[p].scanned && parent != ROOT {
            return Vec::new();
        }
        entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase()));
        entries.truncate(MAX_NODES.saturating_sub(self.nodes.len()));
        let depth = self.nodes[p].depth + 1;
        let mut dirs = Vec::new();
        let (mut add_size, mut add_files) = (0u64, 0u32);
        self.nodes[p].children.reserve(entries.len());
        for e in entries {
            let id = self.nodes.len() as u32;
            let cat = if e.is_dir {
                match Category::of_file(&e.name) {
                    Category::App => Category::App,
                    _ => Category::Folder,
                }
            } else {
                Category::of_file(&e.name)
            };
            if e.is_dir {
                dirs.push(id);
            } else {
                add_size += e.size;
                add_files += 1;
            }
            self.nodes.push(Node {
                name: e.name.into_boxed_str(),
                parent,
                children: Vec::new(),
                size: if e.is_dir { 0 } else { e.size },
                mtime: e.mtime,
                files: if e.is_dir { 0 } else { 1 },
                cat,
                is_dir: e.is_dir,
                scanned: !e.is_dir,
                depth,
            });
            self.nodes[p].children.push(id);
        }
        self.nodes[p].scanned = true;
        let mut cur = parent;
        loop {
            let n = &mut self.nodes[cur as usize];
            n.size += add_size;
            n.files += add_files;
            if cur == ROOT {
                break;
            }
            cur = n.parent;
        }
        self.generation += 1;
        dirs
    }

    pub fn is_within(&self, id: u32, ancestor: u32) -> bool {
        if ancestor == ROOT {
            return true;
        }
        let mut cur = id;
        loop {
            if cur == ancestor {
                return true;
            }
            if cur == ROOT {
                return false;
            }
            cur = self.nodes[cur as usize].parent;
        }
    }

    /// Every indexed descendant of `id` (and `id` itself if it is a file).
    pub fn collect_subtree(&self, id: u32, files_only: bool, out: &mut Vec<u32>) {
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n as usize];
            if !node.is_dir || (!files_only && n != id) {
                out.push(n);
            }
            stack.extend_from_slice(&node.children);
        }
    }

    /// Ids from the virtual root down to `id`, written into `out` without
    /// allocating; returns how many were written (deepest 64 kept).
    pub fn chain_into(&self, id: u32, out: &mut [u32; 64]) -> usize {
        let mut tmp = [0u32; 64];
        let mut n = 0;
        let mut cur = id;
        loop {
            if n < 64 {
                tmp[n] = cur;
                n += 1;
            } else {
                tmp.copy_within(1..64, 0);
                tmp[63] = cur;
            }
            if cur == ROOT {
                break;
            }
            cur = self.nodes[cur as usize].parent;
        }
        for i in 0..n {
            out[i] = tmp[n - 1 - i];
        }
        n
    }

    /// Ids from the virtual root down to `id` (inclusive).
    pub fn chain(&self, id: u32) -> Vec<u32> {
        let mut v = vec![id];
        let mut cur = id;
        while cur != ROOT {
            cur = self.nodes[cur as usize].parent;
            v.push(cur);
        }
        v.reverse();
        v
    }
}

fn mtime_of(p: &Path) -> u64 {
    fs::symlink_metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

/// One `read_dir` pass. Symlinks are listed as files and never followed.
pub fn read_entries(dir: &Path, show_hidden: bool) -> Vec<RawEntry> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let Ok(name) = ent.file_name().into_string() else { continue };
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let Ok(ft) = ent.file_type() else { continue };
        let md = ent.metadata().ok();
        out.push(RawEntry {
            is_dir: ft.is_dir(),
            size: md.as_ref().map_or(0, |m| if ft.is_dir() { 0 } else { m.len() }),
            mtime: md
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs()),
            name,
        });
    }
    out
}

pub fn should_descend(name: &str, cat: Category) -> bool {
    cat == Category::Folder && !SKIP_DIRS.contains(&name)
}

/// Home, iCloud Drive, cloud providers, external volumes.
pub fn discover_storages() -> Vec<(String, PathBuf, Category)> {
    let mut v = Vec::new();
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return v };
    #[cfg(not(target_os = "macos"))]
    {
        return discover_linux(&home);
    }
    #[allow(unreachable_code)]
    v.push(("This Mac · Home".to_string(), home.clone(), Category::Storage));
    let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    if icloud.is_dir() {
        v.push(("iCloud Drive".to_string(), icloud, Category::Cloud));
    }
    if let Ok(rd) = fs::read_dir(home.join("Library/CloudStorage")) {
        for e in rd.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                let raw = e.file_name().to_string_lossy().into_owned();
                v.push((cloud_name(&raw), e.path(), Category::Cloud));
            }
        }
    }
    if let Ok(rd) = fs::read_dir("/Volumes") {
        for e in rd.flatten() {
            // The boot volume appears here as a symlink to "/": skip it.
            if e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()) {
                v.push((e.file_name().to_string_lossy().into_owned(), e.path(), Category::Storage));
            }
        }
    }
    v
}

/// Linux storages: the user's Desktop (projects live there) and Home, cloud
/// folders synced into Home (OneDrive, Google Drive, Dropbox, rclone mounts),
/// and every real mounted drive (/mnt/*, /media/$USER/*, /run/media/$USER/*).
#[cfg(not(target_os = "macos"))]
fn discover_linux(home: &Path) -> Vec<(String, PathBuf, Category)> {
    const CLOUD_DIRS: [(&str, &str); 6] = [("OneDrive", "OneDrive"), ("GoogleDrive", "Google Drive"), ("Google Drive", "Google Drive"), ("gdrive", "Google Drive"), ("Dropbox", "Dropbox"), ("pCloudDrive", "pCloud")];
    let host = fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_else(|_| "Ubuntu".into());
    let mut v = Vec::new();
    let desktop = home.join("Desktop");
    if desktop.is_dir() {
        v.push((format!("{host} · Desktop"), desktop, Category::Storage));
    }
    v.push((format!("{host} · Home"), home.to_path_buf(), Category::Storage));
    for (dir, label) in CLOUD_DIRS {
        let p = home.join(dir);
        if p.is_dir() {
            v.push((label.to_string(), p, Category::Cloud));
        }
    }
    let user = std::env::var("USER").unwrap_or_default();
    for base in [PathBuf::from("/mnt"), PathBuf::from("/media").join(&user), PathBuf::from("/run/media").join(&user)] {
        if let Ok(rd) = fs::read_dir(&base) {
            for e in rd.flatten() {
                let p = e.path();
                // Only mount points with content (skip empty placeholder dirs).
                if p.is_dir() && fs::read_dir(&p).map(|mut it| it.next().is_some()).unwrap_or(false) {
                    v.push((format!("Drive · {}", e.file_name().to_string_lossy()), p, Category::Storage));
                }
            }
        }
    }
    v
}

fn cloud_name(raw: &str) -> String {
    let base = raw.split('-').next().unwrap_or(raw);
    let pretty = match base {
        "GoogleDrive" => "Google Drive",
        "OneDrive" => "OneDrive",
        "Dropbox" => "Dropbox",
        "Box" => "Box",
        other => other,
    };
    match raw.split_once('-') {
        Some((_, acct)) if !acct.is_empty() => format!("{pretty} · {acct}"),
        _ => pretty.to_string(),
    }
}

// ───────────────────────── worker pool ─────────────────────────

struct Jobs {
    q: VecDeque<(u32, PathBuf)>,
    stop: bool,
}

struct Shared {
    jobs: Mutex<Jobs>,
    cv: Condvar,
    show_hidden: AtomicBool,
}

pub struct Indexer {
    shared: Arc<Shared>,
    rx: mpsc::Receiver<(u32, Vec<RawEntry>)>,
    pub threads: usize,
    outstanding: usize,
}

impl Indexer {
    pub fn spawn(threads: usize, show_hidden: bool) -> Indexer {
        let shared = Arc::new(Shared {
            jobs: Mutex::new(Jobs { q: VecDeque::new(), stop: false }),
            cv: Condvar::new(),
            show_hidden: AtomicBool::new(show_hidden),
        });
        let (tx, rx) = mpsc::channel();
        let threads = threads.clamp(1, 16);
        for i in 0..threads {
            let (sh, tx) = (shared.clone(), tx.clone());
            let _ = thread::Builder::new().name(format!("zorganic-index-{i}")).spawn(move || {
                loop {
                    let job = {
                        let mut j = sh.jobs.lock().unwrap_or_else(|e| e.into_inner());
                        while j.q.is_empty() && !j.stop {
                            j = sh.cv.wait(j).unwrap_or_else(|e| e.into_inner());
                        }
                        if j.stop {
                            return;
                        }
                        j.q.pop_front()
                    };
                    if let Some((id, path)) = job {
                        let entries = read_entries(&path, sh.show_hidden.load(Ordering::Relaxed));
                        if tx.send((id, entries)).is_err() {
                            return;
                        }
                    }
                }
            });
        }
        Indexer { shared, rx, threads, outstanding: 0 }
    }

    pub fn set_show_hidden(&self, on: bool) {
        self.shared.show_hidden.store(on, Ordering::Relaxed);
    }

    /// `front` = user is looking at it: jump the queue.
    pub fn enqueue(&mut self, id: u32, path: PathBuf, front: bool) {
        let mut j = self.shared.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if front {
            j.q.push_front((id, path));
        } else {
            j.q.push_back((id, path));
        }
        self.outstanding += 1;
        self.shared.cv.notify_one();
    }

    /// Insert up to `max_dirs` finished listings; returns how many landed.
    pub fn drain(&mut self, tree: &mut Tree, max_dirs: usize) -> usize {
        let mut n = 0;
        while n < max_dirs {
            let Ok((id, entries)) = self.rx.try_recv() else { break };
            self.outstanding = self.outstanding.saturating_sub(1);
            n += 1;
            for d in tree.insert_children(id, entries) {
                let node = tree.node(d);
                if tree.len() < MAX_NODES && should_descend(&node.name, node.cat) {
                    if let Some(p) = tree.path_of(d) {
                        self.enqueue(d, p, false);
                    }
                }
            }
        }
        n
    }

    pub fn busy(&self) -> bool {
        self.outstanding > 0
    }

    pub fn pending(&self) -> usize {
        self.outstanding
    }

    /// Drop queued work (rescan).
    pub fn clear(&mut self) {
        let mut j = self.shared.jobs.lock().unwrap_or_else(|e| e.into_inner());
        self.outstanding = self.outstanding.saturating_sub(j.q.len());
        j.q.clear();
    }
}

impl Drop for Indexer {
    fn drop(&mut self) {
        // Workers are detached: one may be blocked on a slow network volume.
        let mut j = self.shared.jobs.lock().unwrap_or_else(|e| e.into_inner());
        j.stop = true;
        self.shared.cv.notify_all();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A small fixture tree on disk.
    pub fn fixture(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("zorganic-fs-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["src/core", "media", "docs", "node_modules/pkg", ".hidden"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        let files: [(&str, usize); 8] = [
            ("src/main.rs", 120),
            ("src/core/engine.rs", 400),
            ("media/clip.mov", 5000),
            ("media/photo.png", 900),
            ("docs/readme.md", 80),
            ("docs/spec.pdf", 3000),
            ("node_modules/pkg/index.js", 10),
            (".hidden/secret.txt", 5),
        ];
        for (f, n) in files {
            fs::write(root.join(f), "x".repeat(n)).unwrap();
        }
        root
    }

    pub fn index_all(root: &Path) -> Tree {
        let mut t = Tree::new();
        let s = t.add_storage("Fixture", root.to_path_buf(), Category::Storage);
        let mut ix = Indexer::spawn(4, false);
        ix.enqueue(s, root.to_path_buf(), true);
        let t0 = Instant::now();
        while ix.busy() && t0.elapsed() < Duration::from_secs(5) {
            if ix.drain(&mut t, 64) == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        t
    }

    #[test]
    fn categories() {
        assert_eq!(Category::of_file("A.RS"), Category::Code);
        assert_eq!(Category::of_file("clip.MOV"), Category::Video);
        assert_eq!(Category::of_file("noext"), Category::Other);
        assert_eq!(Category::parse("videos"), Some(Category::Video));
        assert_eq!(Category::parse("dir"), Some(Category::Folder));
        for c in Category::ALL {
            assert!(!c.icon().is_empty());
        }
    }

    #[test]
    fn parallel_index_aggregates_and_resolves_paths() {
        let root = fixture("index");
        let t = index_all(&root);
        let storage = t.storages()[0].0;
        let s = t.node(storage);
        // node_modules is listed but not descended; .hidden is skipped.
        assert_eq!(s.files, 6, "files aggregated up the chain");
        assert_eq!(s.size, 120 + 400 + 5000 + 900 + 80 + 3000);
        assert_eq!(t.node(ROOT).size, s.size);
        let nm = t.find_path(&root.join("node_modules")).expect("listed");
        assert!(!t.node(nm).scanned);
        assert!(t.find_path(&root.join(".hidden")).is_none());
        let engine = t.find_path(&root.join("src/core/engine.rs")).unwrap();
        assert_eq!(t.path_of(engine).unwrap(), root.join("src/core/engine.rs"));
        assert_eq!(t.node(engine).cat, Category::Code);
        let src = t.find_path(&root.join("src")).unwrap();
        assert!(t.is_within(engine, src));
        assert!(!t.is_within(src, engine));
        // Folders sort before files.
        let first = t.node(src).children[0];
        assert!(t.node(first).is_dir);
        let mut files = Vec::new();
        t.collect_subtree(src, true, &mut files);
        assert_eq!(files.len(), 2);
        assert_eq!(t.chain(engine).len(), 5); // root, storage, src, core, engine
        let mut buf = [0u32; 64];
        let n = t.chain_into(engine, &mut buf);
        assert_eq!(&buf[..n], &t.chain(engine)[..]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn discovers_home_storage() {
        let s = discover_storages();
        assert!(s.iter().any(|(n, _, _)| n.starts_with("This Mac") || n.ends_with("· Home")));
        assert_eq!(cloud_name("GoogleDrive-max@gmail.com"), "Google Drive · max@gmail.com");
    }
}
