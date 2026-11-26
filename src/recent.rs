//! The list of recently used documents, kept in a small text file in the
//! computer's usual settings folder.

use std::path::{Path, PathBuf};

const MAX: usize = 10;

fn store_path() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("MDW_CONFIG_DIR") {
        return Some(PathBuf::from(dir).join("recent.txt"));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let dir = if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Markdown Writer"))
    } else if cfg!(target_os = "macos") {
        home.map(|h| h.join("Library/Application Support/Markdown Writer"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|h| h.join(".config")))
            .map(|c| c.join("markdown-writer"))
    }?;
    Some(dir.join("recent.txt"))
}

pub fn load() -> Vec<PathBuf> {
    store_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).take(MAX).collect())
        .unwrap_or_default()
}

fn save(list: &[PathBuf]) {
    let Some(p) = store_path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let body: Vec<String> = list.iter().map(|p| p.to_string_lossy().to_string()).collect();
    let _ = std::fs::write(p, body.join("\n"));
}

/// Put a document at the top of the list (no duplicates, at most ten).
pub fn push(list: &mut Vec<PathBuf>, path: &Path) {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    list.retain(|p| p != &path);
    list.insert(0, path);
    list.truncate(MAX);
    save(list);
}

pub fn remove(list: &mut Vec<PathBuf>, path: &Path) {
    list.retain(|p| p != path);
    save(list);
}

pub fn clear(list: &mut Vec<PathBuf>) {
    list.clear();
    save(list);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_without_duplicates() {
        let dir = std::env::temp_dir().join(format!("mdw-recent-test-{}", std::process::id()));
        std::env::set_var("MDW_CONFIG_DIR", &dir);
        let mut l = Vec::new();
        for i in 0..12 {
            push(&mut l, Path::new(&format!("/nowhere/doc{i}.md")));
        }
        push(&mut l, Path::new("/nowhere/doc5.md"));
        assert_eq!(l.len(), 10);
        assert_eq!(l[0], PathBuf::from("/nowhere/doc5.md"));
        assert_eq!(l.iter().filter(|p| p.ends_with("doc5.md")).count(), 1);
        assert_eq!(load(), l);
        let _ = std::fs::remove_dir_all(dir);
    }
}
