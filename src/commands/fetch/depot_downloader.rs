use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};
use tempfile::{NamedTempFile, TempDir};
use tracing::{Level, debug, enabled, info};

use super::Fetch;

pub(super) struct Snapshot {
    directory: TempDir,
    pub manifests: BTreeMap<u32, u64>,
}

impl Snapshot {
    pub(super) fn group_files(
        &self,
        paths: &mut BTreeSet<PathBuf>,
    ) -> Result<BTreeMap<u32, BTreeSet<PathBuf>>> {
        let mut groups: BTreeMap<u32, BTreeSet<PathBuf>> = BTreeMap::new();
        if paths.is_empty() {
            return Ok(groups);
        }
        for (&depot, &manifest) in &self.manifests {
            let file = self
                .directory
                .path()
                .join(format!("manifest_{depot}_{manifest}.txt"));
            let mut reader = BufReader::new(File::open(&file)?);
            let mut line = String::new();
            while reader.read_line(&mut line)? != 0 {
                if let Some(name) = manifest_file_name(line.trim_end_matches(['\r', '\n'])) {
                    let path = PathBuf::from(name.replace('\\', "/"));
                    if paths.remove(&path) {
                        groups.entry(depot).or_default().insert(path);
                    }
                }
                if paths.is_empty() {
                    return Ok(groups);
                }
                line.clear();
            }
        }
        Ok(groups)
    }
}

fn manifest_file_name(mut line: &str) -> Option<&str> {
    // The text manifest has four fixed columns followed by the full filename.
    let (size, rest) = line.trim_start().split_once(char::is_whitespace)?;
    size.parse::<u64>().ok()?;
    line = rest;
    for _ in 0..3 {
        (_, line) = line.trim_start().split_once(char::is_whitespace)?;
    }
    Some(line.trim_start())
}

impl Fetch {
    pub(super) fn manifest_snapshot(&self, app: i64) -> Result<Snapshot> {
        let directory = TempDir::new().context("Failed to create a Steam manifest directory")?;
        self.run_depot_downloader(app, directory.path(), |command| {
            command.arg("-manifest-only");
        })?;

        let mut manifests = BTreeMap::new();
        for file in fs::read_dir(directory.path())? {
            let name = file?.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some((depot, manifest)) = name
                .strip_prefix("manifest_")
                .and_then(|name| name.strip_suffix(".txt"))
                .and_then(|name| name.split_once('_'))
            else {
                continue;
            };
            manifests.insert(depot.parse()?, manifest.parse()?);
        }
        ensure!(
            !manifests.is_empty(),
            "DepotDownloader returned no manifests for Steam app {app}"
        );
        Ok(Snapshot {
            directory,
            manifests,
        })
    }

    pub(super) fn download_full(&self, install: &Path, app: i64) -> Result<()> {
        info!(app, "Downloading full Steam app");
        self.run_depot_downloader(app, install, |command| {
            command.arg("-validate");
        })
    }

    pub(super) fn download_depot_files(
        &self,
        install: &Path,
        app: i64,
        depot: u32,
        manifest: u64,
        files: &BTreeSet<PathBuf>,
    ) -> Result<()> {
        ensure!(!files.is_empty(), "DepotDownloader file list is empty");
        let mut list =
            NamedTempFile::new().context("Failed to create a DepotDownloader file list")?;
        for file in files {
            let name = file.to_str().context("Steam depot path must be UTF-8")?;
            ensure!(
                !name.contains(['\n', '\r']),
                "Invalid Steam depot path {name:?}"
            );
            writeln!(list, "{}", name.replace('\\', "/"))?;
        }
        list.flush()?;
        info!(
            app,
            depot,
            files = files.len(),
            "Downloading selected Steam depot files"
        );
        self.run_depot_downloader(app, install, |command| {
            command
                .arg("-depot")
                .arg(depot.to_string())
                .arg("-manifest")
                .arg(manifest.to_string())
                .arg("-filelist")
                .arg(list.path())
                .arg("-validate");
        })?;
        for file in files {
            let file = install.join(file);
            ensure!(
                file.is_file(),
                "DepotDownloader did not download {}",
                file.display()
            );
        }
        Ok(())
    }

    fn run_depot_downloader(
        &self,
        app: i64,
        directory: &Path,
        configure: impl FnOnce(&mut Command),
    ) -> Result<()> {
        let mut command = Command::new(&self.depot_downloader);
        command
            .arg("-app")
            .arg(app.to_string())
            .arg("-dir")
            .arg(directory);
        if self.steam_username != "anonymous" {
            command.arg("-username").arg(&self.steam_username);
        }
        let password_index = self
            .steam_password
            .as_ref()
            .filter(|_| self.steam_username != "anonymous")
            .map(|password| {
                command.arg("-password");
                let index = command.get_args().len();
                command.arg(password);
                index
            });
        configure(&mut command);
        if enabled!(Level::DEBUG) {
            let mut args: Vec<_> = command.get_args().collect();
            if let Some(index) = password_index {
                args[index] = OsStr::new("[redacted]");
            }
            debug!(program = ?command.get_program(), ?args, "Starting DepotDownloader");
        }
        let status = command
            .status()
            .context("Failed to start DepotDownloader")?;
        ensure!(status.success(), "DepotDownloader exited with {status}");
        Ok(())
    }
}
