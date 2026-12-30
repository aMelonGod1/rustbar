//! Frecency-based launcher ranking, smart fuzzy matching, and fast file search
//! (Voidtools Everything `es.exe` when installed, with a bounded fallback scan).

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FALLBACK_MAX_DEPTH: usize = 3;
const FALLBACK_MAX_ENTRIES: usize = 1500;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FrecencyEntry {
    count: u32,
    last_used_secs: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FrecencyStore {
    #[serde(default)]
    entries: HashMap<String, FrecencyEntry>,
}

impl FrecencyStore {
    /// Loads frecency data from `%APPDATA%\rustbar\frecency.json`, returning an
    /// empty store if the file does not exist or cannot be parsed.
    pub fn load() -> Self {
        let Some(path) = store_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    /// Persists frecency data to `%APPDATA%\rustbar\frecency.json`.
    pub fn save(&self) {
        let Some(path) = store_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    /// Records a launch/selection for `key`, incrementing frequency and updating
    /// the last-used timestamp.
    pub fn record_use(&mut self, key: &str) {
        let norm = key.trim().to_ascii_lowercase();
        if norm.is_empty() {
            return;
        }
        let now = unix_now();
        let entry = self.entries.entry(norm).or_insert(FrecencyEntry {
            count: 0,
            last_used_secs: now,
        });
        entry.count = entry.count.saturating_add(1);
        entry.last_used_secs = now;
    }

    /// Computes a recency-weighted frequency score for `key`.
    pub fn score(&self, key: &str) -> u32 {
        let norm = key.trim().to_ascii_lowercase();
        let Some(entry) = self.entries.get(&norm) else {
            return 0;
        };
        let age = unix_now().saturating_sub(entry.last_used_secs);
        let weight = if age < 3_600 {
            4
        } else if age < 86_400 {
            3
        } else if age < 7 * 86_400 {
            2
        } else {
            1
        };
        entry.count.saturating_mul(weight).min(500)
    }
}

fn store_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("rustbar").join("frecency.json"))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Fast case-insensitive fuzzy scorer with exact, prefix, word-boundary, and
/// consecutive-character bonuses. Returns `None` if `query` is not a
/// subsequence of `candidate`.
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let q: Vec<char> = query.trim().to_ascii_lowercase().chars().collect();
    if q.is_empty() {
        return Some(0);
    }
    let c_lower: Vec<char> = candidate.to_ascii_lowercase().chars().collect();
    if c_lower.is_empty() || q.len() > c_lower.len() {
        return None;
    }

    // Fast path bonuses for exact / prefix / substring matches.
    let q_str: String = q.iter().collect();
    let c_str: String = c_lower.iter().collect();
    let mut bonus: i32 = 0;
    if c_str == q_str {
        bonus += 300;
    } else if c_str.starts_with(&q_str) {
        bonus += 180;
    } else if c_str.contains(&q_str) {
        bonus += 80;
    }

    let mut qi = 0usize;
    let mut prev_match: Option<usize> = None;
    let mut score: i32 = bonus;

    for (ci, &ch) in c_lower.iter().enumerate() {
        if qi < q.len() && ch == q[qi] {
            score += 12;
            if ci == 0 {
                score += 24;
            } else if is_word_boundary(c_lower[ci - 1]) {
                score += 18;
            }
            if let Some(prev) = prev_match {
                if ci == prev + 1 {
                    score += 15;
                } else {
                    score -= ((ci - prev - 1) as i32).min(10);
                }
            }
            prev_match = Some(ci);
            qi += 1;
            if qi == q.len() {
                break;
            }
        }
    }

    if qi != q.len() {
        return None;
    }

    // Prefer more concise candidate names on ties.
    let extra_len = (c_lower.len().saturating_sub(q.len())) as i32;
    Some(score - extra_len.min(40))
}

fn is_word_boundary(ch: char) -> bool {
    matches!(ch, ' ' | '-' | '_' | '.' | '/' | '\\' | '(' | '[')
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMatch {
    pub name: String,
    pub path: String,
}

/// Searches files rapidly using Voidtools Everything CLI (`es.exe`) when
/// installed, falling back to a bounded depth-limited (`<= 3`, `<= 1500`
/// entries) scan of `Desktop`, `Downloads`, and `Documents`.
pub fn search_files_fast(query: &str, limit: usize) -> Vec<FileMatch> {
    let q = query.trim();
    if q.is_empty() || limit == 0 {
        return Vec::new();
    }

    if let Some(es_path) = find_everything_cli() {
        if let Some(matches) = query_everything_cli(&es_path, q, limit) {
            return matches;
        }
    }

    fallback_scan_user_folders(q, limit)
}

fn find_everything_cli() -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join("es.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for fixed in [
        r"C:\Program Files\Everything\es.exe",
        r"C:\Program Files (x86)\Everything\es.exe",
    ] {
        let p = PathBuf::from(fixed);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn query_everything_cli(es_path: &Path, query: &str, limit: usize) -> Option<Vec<FileMatch>> {
    let output = Command::new(es_path)
        .args(["-n", &limit.to_string(), query])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut results = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let name = Path::new(trimmed)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(trimmed)
            .to_string();
        results.push(FileMatch {
            name,
            path: trimmed.to_string(),
        });
        if results.len() >= limit {
            break;
        }
    }
    Some(results)
}

fn fallback_scan_user_folders(query: &str, limit: usize) -> Vec<FileMatch> {
    let Some(home) = std::env::var_os("USERPROFILE") else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    let roots = [
        home.join("Desktop"),
        home.join("Downloads"),
        home.join("Documents"),
    ];

    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
    for root in roots {
        if root.is_dir() {
            queue.push_back((root, 0));
        }
    }

    let mut visited = 0usize;
    let mut scored: Vec<(i32, FileMatch)> = Vec::new();

    while let Some((dir, depth)) = queue.pop_front() {
        if visited >= FALLBACK_MAX_ENTRIES {
            break;
        }
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in read_dir.flatten() {
            visited += 1;
            if visited > FALLBACK_MAX_ENTRIES {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name.eq_ignore_ascii_case("node_modules") || name == "target"
            {
                continue;
            }

            if let Some(sc) = fuzzy_score(query, &name) {
                scored.push((
                    sc,
                    FileMatch {
                        name: name.clone(),
                        path: path.to_string_lossy().to_string(),
                    },
                ));
            }

            if depth < FALLBACK_MAX_DEPTH && path.is_dir() {
                queue.push_back((path, depth + 1));
            }
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    scored.into_iter().take(limit).map(|(_, m)| m).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_score_ranks_exact_prefix_and_word_boundary() {
        assert!(fuzzy_score("vsc", "Visual Studio Code").is_some());
        assert!(fuzzy_score("xyz", "Visual Studio Code").is_none());

        let exact = fuzzy_score("firefox", "Firefox").unwrap();
        let prefix = fuzzy_score("fire", "Firefox").unwrap();
        let sub = fuzzy_score("fox", "Firefox").unwrap();
        assert!(exact > prefix);
        assert!(prefix > sub);
    }

    #[test]
    fn frecency_records_and_scores_case_insensitively() {
        let mut store = FrecencyStore::default();
        assert_eq!(store.score("Firefox"), 0);

        store.record_use("Firefox");
        let s1 = store.score("firefox");
        assert!(s1 > 0);

        store.record_use("FIREFOX");
        let s2 = store.score("Firefox");
        assert!(s2 > s1);
    }
}
