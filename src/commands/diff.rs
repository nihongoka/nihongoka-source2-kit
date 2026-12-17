use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    process::Command,
};

use anyhow::{Context, Result, ensure};
use clap::Args;
use nihongoka_source2_kit::Manifest;
use serde::Serialize;

use super::relative_path;

/// Count added, modified and removed translation keys in Git.
#[derive(Args)]
pub struct Diff {
    /// Earlier commit or tag. Omit to count all keys as additions.
    #[arg(short, long)]
    base: Option<String>,
    /// Commit or tag to compare against the base.
    #[arg(long, default_value = "HEAD")]
    head: String,
    /// Language to compare. Defaults to the head manifest's base language.
    #[arg(short, long)]
    language: Option<String>,
    /// Print machine-readable file counts and totals.
    #[arg(long)]
    json: bool,
}

#[derive(Default, Serialize, PartialEq)]
struct Counts {
    added: usize,
    modified: usize,
    removed: usize,
}

#[derive(Default, Serialize)]
struct Report {
    files: BTreeMap<String, Counts>,
    total: Counts,
}

type Tokens = HashMap<String, String>;
type Blobs = BTreeMap<String, String>;

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .context("Failed to run Git")?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

struct Snapshot {
    manifest: Option<Manifest>,
    blobs: Blobs,
}

impl Snapshot {
    fn read(root: &Path, revision: &str) -> Result<Self> {
        let commit = String::from_utf8(git(
            root,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{revision}^{{commit}}"),
            ],
        )?)
        .with_context(|| format!("Invalid commit {revision:?}"))?;
        let tree = git(
            root,
            &[
                "ls-tree",
                "-rz",
                commit.trim(),
                "--",
                ".nihongoka.yaml",
                "translate",
            ],
        )?;
        let mut manifest = None;
        let mut blobs = Blobs::new();
        for record in tree.split(|&b| b == 0).filter(|r| !r.is_empty()) {
            let (meta, path) = std::str::from_utf8(record)?
                .split_once('\t')
                .context("Invalid Git tree entry")?;
            let id = meta
                .split_whitespace()
                .last()
                .context("Missing Git object ID")?;
            if path == ".nihongoka.yaml" {
                manifest = Some(
                    serde_saphyr::from_slice(&git(root, &["cat-file", "blob", id])?)
                        .with_context(|| format!("Failed to parse {revision}:.nihongoka.yaml"))?,
                );
            } else if let Some(name) = path.strip_prefix("translate/") {
                blobs.insert(name.into(), id.into());
            }
        }
        Ok(Self { manifest, blobs })
    }

    fn files(&self, language: &str) -> Result<Blobs> {
        let mut files = Blobs::new();
        let Some(manifest) = &self.manifest else {
            return Ok(files);
        };
        for asset in manifest.assets.values().flat_map(|assets| assets.values()) {
            let Some(translation) = &asset.translate else {
                continue;
            };
            let (template, _, _) = translation.settings();
            if language != manifest.language.base && !template.contains("$LANG$") {
                continue;
            }
            let path = template.replace("$LANG$", language);
            relative_path(&path)?;
            if let Some(id) = self.blobs.get(&path) {
                files.insert(path, id.clone());
            }
        }
        Ok(files)
    }
}

fn tokens(root: &Path, id: Option<&String>, path: &str) -> Result<Tokens> {
    let Some(id) = id else {
        return Ok(Tokens::new());
    };
    serde_saphyr::from_slice(&git(root, &["cat-file", "blob", id])?)
        .with_context(|| format!("Failed to parse translate/{path} ({id})"))
}

fn compare(root: &Path, before: &Blobs, after: &Blobs) -> Result<Report> {
    let mut report = Report::default();
    let paths: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    for path in paths {
        if before.get(path) == after.get(path) {
            continue;
        }
        let old = tokens(root, before.get(path), path)?;
        let new = tokens(root, after.get(path), path)?;
        let counts = Counts {
            added: new.keys().filter(|key| !old.contains_key(*key)).count(),
            modified: new
                .iter()
                .filter(|(key, value)| old.get(*key).is_some_and(|v| v != *value))
                .count(),
            removed: old.keys().filter(|key| !new.contains_key(*key)).count(),
        };
        if counts == Counts::default() {
            continue;
        }
        report.total.added += counts.added;
        report.total.modified += counts.modified;
        report.total.removed += counts.removed;
        report.files.insert(path.clone(), counts);
    }
    Ok(report)
}

impl Diff {
    pub fn run(&self, root: &Path) -> Result<()> {
        let head = Snapshot::read(root, &self.head)?;
        let manifest = head
            .manifest
            .as_ref()
            .with_context(|| format!("Missing .nihongoka.yaml at {}", self.head))?;
        let language = self.language.as_ref().unwrap_or(&manifest.language.base);
        ensure!(
            manifest.language.all().contains(&language),
            "Unknown language {language:?}"
        );
        let before = match &self.base {
            Some(rev) => Snapshot::read(root, rev)?.files(language)?,
            None => Blobs::new(),
        };
        let report = compare(root, &before, &head.files(language)?)?;
        if self.json {
            println!("{}", serde_json::to_string(&report)?);
        } else {
            let width = report
                .files
                .keys()
                .map(String::len)
                .max()
                .unwrap_or(0)
                .max(5);
            println!("{:<width$} {:>8} {:>8} {:>8}", "File", "A", "M", "R");
            for (name, counts) in report
                .files
                .iter()
                .map(|(k, v)| (k.as_str(), v))
                .chain([("Total", &report.total)])
            {
                println!(
                    "{name:<width$} {:>8} {:>8} {:>8}",
                    counts.added, counts.modified, counts.removed
                );
            }
        }
        Ok(())
    }
}
