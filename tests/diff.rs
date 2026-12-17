use std::{fs, path::Path, process::Command};

use anyhow::{Result, ensure};
use serde_json::json;

fn git(root: &Path, args: &[&str]) -> Result<()> {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn commit(root: &Path) -> Result<()> {
    git(root, &["add", "."])?;
    git(
        root,
        &[
            "commit",
            "-m",
            "Translation fixture",
            "-m",
            "Co-authored-by: Codex <codex@openai.com>\nAssisted-by: GPT-6",
        ],
    )
}

#[test]
fn compares_committed_translation_keys_per_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    git(root, &["init"])?;
    let translations = root.join("translate");
    fs::create_dir(&translations)?;
    fs::write(
        root.join(".nihongoka.yaml"),
        r#"
appid: 570
language: {base: english, targets: [japanese]}
assets:
  dota:
    a: {translate: a_$LANG$.yaml}
    b: {translate: b_$LANG$.yaml}
    c: {translate: c_$LANG$.yaml}
    shared: {translate: shared}
"#,
    )?;
    fs::write(
        translations.join("a_japanese.yaml"),
        "A: 甲\nB: 乙\nC: 丙\n",
    )?;
    fs::write(translations.join("b_japanese.yaml"), "Old: 古い\n")?;
    commit(root)?;
    fs::write(
        translations.join("a_japanese.yaml"),
        "B: '乙'\nA: |-\n  新しい\n  値\nD: 丁\n",
    )?;
    fs::remove_file(translations.join("b_japanese.yaml"))?;
    fs::write(translations.join("c_japanese.yaml"), "New: 新しい\n")?;
    fs::write(translations.join("shared"), "Base: English\n")?;
    commit(root)?;
    // Neither local edits nor an absent working-tree manifest affect Git snapshots.
    fs::remove_file(root.join(".nihongoka.yaml"))?;
    fs::write(translations.join("a_japanese.yaml"), "{}")?;
    let diff = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_nihongoka-source2-kit"))
            .arg("--repo-path")
            .arg(root)
            .args(["diff", "--json"])
            .args(args)
            .output()
    };
    let report = |args: &[&str]| -> Result<serde_json::Value> {
        let output = diff(args)?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    let result = report(&["--base", "HEAD^", "-l", "japanese"])?;
    assert_eq!(result["total"], json!({"added":2,"modified":1,"removed":2}));
    assert_eq!(
        result["files"]["a_japanese.yaml"],
        json!({"added":1,"modified":1,"removed":1})
    );
    assert_eq!(report(&[])?["total"]["added"], 1);
    assert_eq!(
        report(&["--head", "HEAD^", "-l", "japanese"])?["total"]["added"],
        4
    );
    assert_eq!(report(&["--base", "HEAD"])?["files"], json!({}));
    assert!(!diff(&["--base", "invalid-revision"])?.status.success());
    assert!(!diff(&["-l", "unknown"])?.status.success());
    Ok(())
}
