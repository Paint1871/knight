use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: String, // "add" | "del" | "ctx"
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub status: String, // "added" | "modified" | "deleted"
    pub additions: usize,
    pub deletions: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckpointManifest {
    project_dir: String,
    files: Vec<String>,
}

const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_FILES: usize = 150;

fn should_skip_dir(name: &str) -> bool {
    matches!(name, ".git" | "node_modules" | "target" | "dist" | "_knight")
}

fn collect_snapshot_files_inner(base: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 6 || out.len() >= MAX_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if should_skip_dir(name) {
            continue;
        }
        if path.is_dir() {
            collect_snapshot_files_inner(base, &path, depth + 1, out);
        } else if path.is_file() {
            if let Ok(meta) = entry.metadata() {
                if meta.len() > MAX_FILE_BYTES {
                    continue;
                }
            }
            if let Ok(rel) = path.strip_prefix(base) {
                out.push(rel.to_path_buf());
            }
        }
        if out.len() >= MAX_FILES {
            break;
        }
    }
}

fn collect_text_map(root: &Path) -> HashMap<String, String> {
    let mut rels = Vec::new();
    collect_snapshot_files_inner(root, root, 0, &mut rels);
    let mut map = HashMap::new();
    for rel in rels {
        let abs = root.join(&rel);
        if let Ok(bytes) = fs::read(&abs) {
            // Skip binary files containing null bytes
            if bytes.contains(&0) {
                continue;
            }
            let key = rel.to_string_lossy().to_string();
            let text = String::from_utf8_lossy(&bytes).to_string();
            map.insert(key, text);
        }
    }
    map
}

fn checkpoint_root(projects_root: &Path, agent_id: &str) -> PathBuf {
    projects_root.join("_knight").join("checkpoints").join(agent_id)
}

pub fn create_checkpoint(
    projects_root: &Path,
    agent_id: &str,
    project_dir: &Path,
) -> Result<(), String> {
    let cp_dir = checkpoint_root(projects_root, agent_id);
    let before_dir = cp_dir.join("before");
    fs::create_dir_all(&before_dir).map_err(|e| format!("Failed creating checkpoint dir: {e}"))?;

    let mut rels = Vec::new();
    if project_dir.is_dir() {
        collect_snapshot_files_inner(project_dir, project_dir, 0, &mut rels);
    }

    let mut saved_files = Vec::new();
    for rel in rels {
        let src = project_dir.join(&rel);
        if let Ok(bytes) = fs::read(&src) {
            if bytes.contains(&0) {
                continue;
            }
            let dst = before_dir.join(&rel);
            if let Some(parent) = dst.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::write(&dst, &bytes).is_ok() {
                saved_files.push(rel.to_string_lossy().to_string());
            }
        }
    }
    saved_files.sort();

    let manifest = CheckpointManifest {
        project_dir: project_dir.to_string_lossy().to_string(),
        files: saved_files,
    };
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("Failed serializing checkpoint manifest: {e}"))?;
    fs::write(cp_dir.join("manifest.json"), json)
        .map_err(|e| format!("Failed writing checkpoint manifest: {e}"))?;

    Ok(())
}

fn diff_lines_with_context(old_text: &str, new_text: &str) -> (usize, usize, Vec<DiffLine>) {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();

    if old_lines == new_lines {
        return (0, 0, Vec::new());
    }

    // Fallback for huge files to avoid O(N*M) blowup
    if old_lines.len().saturating_mul(new_lines.len()) > 250_000 {
        let mut out = Vec::new();
        for l in old_lines.iter().take(120) {
            out.push(DiffLine {
                kind: "del".to_string(),
                text: (*l).to_string(),
            });
        }
        for l in new_lines.iter().take(120) {
            out.push(DiffLine {
                kind: "add".to_string(),
                text: (*l).to_string(),
            });
        }
        return (new_lines.len(), old_lines.len(), out);
    }

    let n = old_lines.len();
    let m = new_lines.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            if old_lines[i] == new_lines[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    let mut raw: Vec<DiffLine> = Vec::new();
    let mut i = 0;
    let mut j = 0;
    let mut additions = 0usize;
    let mut deletions = 0usize;

    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            raw.push(DiffLine {
                kind: "ctx".to_string(),
                text: old_lines[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            raw.push(DiffLine {
                kind: "del".to_string(),
                text: old_lines[i].to_string(),
            });
            deletions += 1;
            i += 1;
        } else {
            raw.push(DiffLine {
                kind: "add".to_string(),
                text: new_lines[j].to_string(),
            });
            additions += 1;
            j += 1;
        }
    }
    while i < n {
        raw.push(DiffLine {
            kind: "del".to_string(),
            text: old_lines[i].to_string(),
        });
        deletions += 1;
        i += 1;
    }
    while j < m {
        raw.push(DiffLine {
            kind: "add".to_string(),
            text: new_lines[j].to_string(),
        });
        additions += 1;
        j += 1;
    }

    // Keep up to 3 lines of context around changed lines
    let mut keep = vec![false; raw.len()];
    for (idx, line) in raw.iter().enumerate() {
        if line.kind != "ctx" {
            let start = idx.saturating_sub(3);
            let end = (idx + 4).min(raw.len());
            for k in start..end {
                keep[k] = true;
            }
        }
    }

    let mut trimmed = Vec::with_capacity(240);
    let mut skipped_run = false;
    for (idx, line) in raw.into_iter().enumerate() {
        if keep[idx] {
            skipped_run = false;
            trimmed.push(line);
            if trimmed.len() >= 240 {
                break;
            }
        } else if !skipped_run {
            skipped_run = true;
            if !trimmed.is_empty() {
                trimmed.push(DiffLine {
                    kind: "ctx".to_string(),
                    text: "...".to_string(),
                });
            }
        }
    }

    (additions, deletions, trimmed)
}

pub fn compute_checkpoint_diff(
    projects_root: &Path,
    agent_id: &str,
) -> Result<Vec<FileDiff>, String> {
    let cp_dir = checkpoint_root(projects_root, agent_id);
    let manifest_raw = fs::read_to_string(cp_dir.join("manifest.json"))
        .map_err(|e| format!("Checkpoint manifest not found for agent '{agent_id}': {e}"))?;
    let manifest: CheckpointManifest = serde_json::from_str(&manifest_raw)
        .map_err(|e| format!("Invalid checkpoint manifest: {e}"))?;

    let before_dir = cp_dir.join("before");
    let project_dir = PathBuf::from(&manifest.project_dir);

    let before_map = collect_text_map(&before_dir);
    let after_map = if project_dir.is_dir() {
        collect_text_map(&project_dir)
    } else {
        HashMap::new()
    };

    let mut all_paths: BTreeSet<String> = BTreeSet::new();
    for k in before_map.keys() {
        all_paths.insert(k.clone());
    }
    for k in after_map.keys() {
        all_paths.insert(k.clone());
    }

    let mut diffs = Vec::new();
    for rel in all_paths {
        match (before_map.get(&rel), after_map.get(&rel)) {
            (None, Some(new_text)) => {
                let mut lines: Vec<DiffLine> = new_text
                    .lines()
                    .take(180)
                    .map(|l| DiffLine {
                        kind: "add".to_string(),
                        text: l.to_string(),
                    })
                    .collect();
                let total_adds = new_text.lines().count();
                if total_adds > 180 {
                    lines.push(DiffLine {
                        kind: "ctx".to_string(),
                        text: format!("... (+{} more lines)", total_adds - 180),
                    });
                }
                diffs.push(FileDiff {
                    path: rel,
                    status: "added".to_string(),
                    additions: total_adds,
                    deletions: 0,
                    lines,
                });
            }
            (Some(old_text), None) => {
                let total_dels = old_text.lines().count();
                let lines = old_text
                    .lines()
                    .take(120)
                    .map(|l| DiffLine {
                        kind: "del".to_string(),
                        text: l.to_string(),
                    })
                    .collect();
                diffs.push(FileDiff {
                    path: rel,
                    status: "deleted".to_string(),
                    additions: 0,
                    deletions: total_dels,
                    lines,
                });
            }
            (Some(old_text), Some(new_text)) => {
                if old_text != new_text {
                    let (adds, dels, lines) = diff_lines_with_context(old_text, new_text);
                    diffs.push(FileDiff {
                        path: rel,
                        status: "modified".to_string(),
                        additions: adds,
                        deletions: dels,
                        lines,
                    });
                }
            }
            (None, None) => {}
        }
    }

    Ok(diffs)
}

pub fn rollback_checkpoint(projects_root: &Path, agent_id: &str) -> Result<String, String> {
    let cp_dir = checkpoint_root(projects_root, agent_id);
    let manifest_raw = fs::read_to_string(cp_dir.join("manifest.json"))
        .map_err(|e| format!("Checkpoint manifest not found: {e}"))?;
    let manifest: CheckpointManifest = serde_json::from_str(&manifest_raw)
        .map_err(|e| format!("Invalid checkpoint manifest: {e}"))?;

    let before_dir = cp_dir.join("before");
    let project_dir = PathBuf::from(&manifest.project_dir);
    fs::create_dir_all(&project_dir)
        .map_err(|e| format!("Failed accessing project dir for rollback: {e}"))?;

    let expected: BTreeSet<String> = manifest.files.iter().cloned().collect();

    // Remove newly added text files that were not in the pre-run snapshot
    let mut current_rels = Vec::new();
    collect_snapshot_files_inner(&project_dir, &project_dir, 0, &mut current_rels);
    let mut removed = 0usize;
    for rel in current_rels {
        let key = rel.to_string_lossy().to_string();
        if !expected.contains(&key) {
            let abs = project_dir.join(&rel);
            if fs::remove_file(&abs).is_ok() {
                removed += 1;
            }
        }
    }

    // Restore every snapshotted file
    let mut restored = 0usize;
    for rel_str in &manifest.files {
        let src = before_dir.join(rel_str);
        let dst = project_dir.join(rel_str);
        if src.is_file() {
            if let Some(parent) = dst.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::copy(&src, &dst).is_ok() {
                restored += 1;
            }
        }
    }

    Ok(format!(
        "Checkpoint wiederhergestellt: {restored} Dateien zurückgesetzt, {removed} neu angelegte Dateien entfernt."
    ))
}
