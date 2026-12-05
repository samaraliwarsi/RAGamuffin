//! Repository-level checks that do not need the app to run.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("app sits inside the repository")
        .to_path_buf()
}

#[test]
fn docs_have_no_empty_code_blocks() {
    let mut problems = Vec::new();
    for name in [
        "Readme.md",
        "architecture.md",
        "Contributing.md",
        "AGENTS.md",
        "app/README.md",
    ] {
        let path = repo_root().join(name);
        if !path.exists() {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("read doc");
        let mut blocks: Vec<Vec<String>> = Vec::new();
        let mut current: Vec<String> = Vec::new();
        let mut inside = false;
        for line in text.lines() {
            if line.trim_start().starts_with("```") {
                if inside {
                    blocks.push(std::mem::take(&mut current));
                }
                inside = !inside;
            } else if inside {
                current.push(line.to_string());
            }
        }
        for (index, block) in blocks.iter().enumerate() {
            if block.iter().all(|line| line.trim().is_empty()) {
                problems.push(format!("{name}: code block {} is empty", index + 1));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn private_data_is_not_tracked() {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root())
        .args(["ls-files", "--", "data", "config.json", "chat_history.json"])
        .output()
        .expect("git must be available");
    let tracked = String::from_utf8_lossy(&output.stdout);
    assert!(
        tracked.trim().is_empty(),
        "private data is tracked by git:\n{tracked}"
    );
}
