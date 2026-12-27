//! Quick Open without its window: the files under a folder, and how well a name
//! matches what was typed.

use std::path::{Path, PathBuf};

const MAX_DEPTH: usize = 8;
const SKIP_DIRS: &[&str] = &[".git", "target", "node_modules", ".hg", ".svn", "__pycache__"];

/// Collect relative file paths under `root`, skipping heavy VCS/build dirs.
pub fn collect_files(root: &Path, show_hidden: bool, max_files: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, String, usize)> = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = stack.pop() {
        if out.len() >= max_files || depth > MAX_DEPTH {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut subdirs = Vec::new();
        for entry in rd.flatten() {
            if out.len() >= max_files {
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !show_hidden && name.starts_with('.') {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if ft.is_dir() {
                if SKIP_DIRS.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                    continue;
                }
                subdirs.push((entry.path(), rel, depth + 1));
            } else if ft.is_file() {
                out.push(rel);
            }
        }
        for sd in subdirs.into_iter().rev() {
            stack.push(sd);
        }
    }
    out.sort_by_key(|a| a.to_ascii_lowercase());
    out
}

/// Zero-allocation ASCII case-insensitive substring search.
fn find_icase(hay: &[u8], needle_low: &[u8]) -> Option<usize> {
    let n = needle_low.len();
    if n == 0 {
        return Some(0);
    }
    if n > hay.len() {
        return None;
    }
    let first = needle_low[0];
    for i in 0..=hay.len() - n {
        if hay[i].to_ascii_lowercase() == first
            && hay[i + 1..i + n].iter().zip(&needle_low[1..]).all(|(&a, &b)| a.to_ascii_lowercase() == b)
        {
            return Some(i);
        }
    }
    None
}

/// Zero-allocation scorer given a pre-lowercased query byte slice.
pub fn fuzzy_score_lower(q: &[u8], candidate: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    let c = candidate.as_bytes();
    let base_start = c.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1);
    let base = &c[base_start..];

    if base.len() == q.len() && base.iter().zip(q).all(|(&a, &b)| a.to_ascii_lowercase() == b) {
        return Some(10_000);
    }
    if base.len() >= q.len() && base[..q.len()].iter().zip(q).all(|(&a, &b)| a.to_ascii_lowercase() == b) {
        return Some(8_000 - (base.len() as i32));
    }
    if let Some(pos) = find_icase(base, q) {
        return Some(6_000 - (pos as i32 * 4) - (base.len() as i32));
    }
    if let Some(pos) = find_icase(c, q) {
        return Some(4_000 - (pos as i32 * 2) - (c.len() as i32));
    }

    let mut score: i32 = 1_000;
    let mut qi = 0usize;
    let mut prev_match: Option<usize> = None;
    for (idx, &raw) in c.iter().enumerate() {
        if raw.to_ascii_lowercase() == q[qi] {
            qi += 1;
            if let Some(pm) = prev_match {
                if idx == pm + 1 {
                    score += 18;
                }
            }
            if idx == 0 || idx == base_start || matches!(c[idx - 1], b'/' | b'_' | b'-' | b'.') {
                score += 24;
            }
            if idx >= base_start {
                score += 8;
            }
            prev_match = Some(idx);
            if qi == q.len() {
                return Some(score - (c.len() as i32));
            }
        }
    }
    None
}

/// Case-insensitive fuzzy/substring score (higher is better, None = no match).
#[cfg(test)]
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    fuzzy_score_lower(q.as_bytes(), candidate)
}

/// Filter and rank `files` against `query`, returning at most `limit` matches.
pub fn filter_files<'a>(files: &'a [String], query: &str, limit: usize) -> Vec<&'a str> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return files.iter().take(limit).map(String::as_str).collect();
    }
    let qb = q.as_bytes();
    let mut scored: Vec<(i32, &str)> = files
        .iter()
        .filter_map(|f| fuzzy_score_lower(qb, f).map(|sc| (sc, f.as_str())))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.truncate(limit);
    scored.into_iter().map(|(_, s)| s).collect()
}

// ------------------------------------------------------------ Win32 modal UI

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_ranks_exact_and_basename_above_deep_matches() {
        let files = vec![
            "docs/app_notes.md".to_string(),
            "src/app.rs".to_string(),
            "src/apple_pie.rs".to_string(),
            "tests/ui/smoke.ps1".to_string(),
        ];
        let res = filter_files(&files, "app.rs", 10);
        assert_eq!(res.first().copied(), Some("src/app.rs"));

        let res2 = filter_files(&files, "smk", 10);
        assert_eq!(res2, vec!["tests/ui/smoke.ps1"]);

        assert!(filter_files(&files, "zzzz", 10).is_empty());
    }

    #[test]
    fn collect_files_skips_git_and_hidden() {
        let dir = std::env::temp_dir().join(format!("notepad-qo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join(".git/config"), "x").unwrap();
        std::fs::write(dir.join(".hidden"), "x").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.join("README.md"), "# hi").unwrap();

        let visible = collect_files(&dir, false, 100);
        assert_eq!(visible, vec!["README.md", "src/main.rs"]);

        let with_hidden = collect_files(&dir, true, 100);
        assert_eq!(with_hidden, vec![".hidden", "README.md", "src/main.rs"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
