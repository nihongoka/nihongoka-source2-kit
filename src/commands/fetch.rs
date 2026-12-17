mod depot_downloader;

use std::{
    collections::{BTreeSet, HashMap, HashSet, hash_map::Entry},
    fs::{self, File},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use clap::Args;
use nihongoka_source2_kit::{Manifest, Repository};
use red_valve::vpk::Vpk;
use tracing::{info, warn};

use super::relative_path;

#[derive(Args)]
pub struct Fetch {
    /// Download destination or an existing game installation root.
    #[arg(env = "NIHONGOKA_GAME_PATH")]
    game_path: PathBuf,
    #[arg(long)]
    skip_download: bool,
    /// Download the whole game before extracting the configured assets.
    #[arg(long, conflicts_with = "skip_download")]
    full: bool,
    /// DepotDownloader executable.
    #[arg(env = "NIHONGOKA_DEPOT_DOWNLOADER", default_value = "DepotDownloader")]
    depot_downloader: PathBuf,
    /// Steam account used by DepotDownloader.
    #[arg(env = "NIHONGOKA_STEAM_USERNAME", default_value = "anonymous")]
    steam_username: String,
    /// Steam account password.
    #[arg(env = "NIHONGOKA_STEAM_PASSWORD", hide_env_values = true)]
    steam_password: Option<String>,
}

struct Asset {
    optional: bool,
    name: String,
    output: PathBuf,
    archive: Option<PathBuf>,
}

impl Asset {
    fn warn_missing(&self) {
        warn!(path = %self.output.display(), "Skipping missing target-language asset");
    }

    fn depot_path(&self) -> PathBuf {
        Path::new("game").join(self.archive.as_ref().unwrap_or(&self.output))
    }
}

impl Fetch {
    pub fn run(&self, repository: &Repository) -> Result<()> {
        let manifest = repository.manifest();
        let mut assets = collect_assets(manifest)?;
        let install = std::path::absolute(&self.game_path)?;
        let mut game = install.join("game");
        let mut archives = HashMap::new();

        if self.full || (!self.skip_download && !assets.is_empty()) {
            let app = manifest.appid;
            let start = self.manifest_snapshot(app)?;
            if self.full {
                self.download_full(&install, app)?;
            } else {
                self.download_selected(&install, app, &mut assets, &mut archives, &start)?;
            }
            let end = self.manifest_snapshot(app)?;
            ensure!(
                start.manifests == end.manifests,
                "Steam app {app} changed during download; retry fetch"
            );
        } else if self.skip_download && !assets.is_empty() && !game.is_dir() {
            game = legacy_steam_game_path(&install, manifest.appid)?;
        }

        for asset in assets {
            let source = game.join(asset.archive.as_ref().unwrap_or(&asset.output));
            if asset.archive.is_some() {
                let path = source;
                let archive = open_archive(&mut archives, path.clone())?;
                if asset.optional && !archive.entries().contains_key(&asset.name) {
                    asset.warn_missing();
                    continue;
                }
                let mut reader = archive.read_file(&asset.name).with_context(|| {
                    format!("Failed to open {:?} in {}", asset.name, path.display())
                })?;
                repository.copy_game_file(&asset.output, &mut reader)?;
            } else {
                let mut reader = match File::open(&source) {
                    Err(err) if asset.optional && err.kind() == std::io::ErrorKind::NotFound => {
                        asset.warn_missing();
                        continue;
                    }
                    result => {
                        result.with_context(|| format!("Failed to open {}", source.display()))?
                    }
                };
                repository.copy_game_file(&asset.output, &mut reader)?;
            }
            info!(path = %asset.output.display(), "Fetched asset");
        }
        Ok(())
    }

    fn download_selected(
        &self,
        install: &Path,
        app: i64,
        assets: &mut Vec<Asset>,
        archives: &mut HashMap<PathBuf, Vpk<File>>,
        snapshot: &depot_downloader::Snapshot,
    ) -> Result<()> {
        let mut missing = assets.iter().map(Asset::depot_path).collect();
        let initial = snapshot.group_files(&mut missing)?;
        // Never extract stale files left by a previous download.
        assets.retain(|asset| {
            if asset.archive.is_none() && asset.optional && missing.remove(&asset.depot_path()) {
                asset.warn_missing();
                return false;
            }
            true
        });
        ensure!(
            missing.is_empty(),
            "Required files are missing from the Steam manifests: {missing:?}"
        );
        for (depot, files) in initial {
            self.download_depot_files(install, app, depot, snapshot.manifests[&depot], &files)?;
        }

        let mut chunks = BTreeSet::new();
        for asset in assets {
            if asset.archive.is_none() {
                continue;
            }
            let path = asset.depot_path();
            let source = install.join(&path);
            let archive = open_archive(archives, source.clone())?;
            let Some(entry) = archive.entries().get(&asset.name) else {
                // Extraction reports missing translations once for all fetch modes.
                ensure!(
                    asset.optional,
                    "Asset {:?} not found in {}",
                    asset.name,
                    source.display()
                );
                continue;
            };
            if let Some(index) = entry.chunk_index() {
                let chunk = archive
                    .chunk_path(index)
                    .context("Missing VPK chunk path")?;
                chunks.insert(chunk.strip_prefix(install)?.to_path_buf());
            }
        }
        let groups = snapshot.group_files(&mut chunks)?;
        ensure!(
            chunks.is_empty(),
            "Required VPK chunks are missing from the Steam manifests: {chunks:?}"
        );
        for (depot, files) in groups {
            self.download_depot_files(install, app, depot, snapshot.manifests[&depot], &files)?;
        }
        Ok(())
    }
}

fn legacy_steam_game_path(install: &Path, app: i64) -> Result<PathBuf> {
    let steamapps = install.join("steamapps");
    let state = steamapps.join(format!("appmanifest_{app}.acf"));
    let contents = fs::read_to_string(&state)
        .with_context(|| format!("Failed to read Steam app state {}", state.display()))?;
    let directory = contents
        .lines()
        .find_map(|line| {
            let value = line.trim().strip_prefix("\"installdir\"")?;
            value.trim().strip_prefix('"')?.strip_suffix('"')
        })
        .context("Missing Steam installdir")?;
    let path = relative_path(directory)?;
    ensure!(path.components().count() == 1, "Invalid Steam installdir");
    Ok(steamapps.join("common").join(path).join("game"))
}

fn collect_assets(manifest: &Manifest) -> Result<Vec<Asset>> {
    let mut assets_to_fetch = Vec::new();
    let mut outputs = HashSet::new();
    for (directory, assets) in &manifest.assets {
        let directory = relative_path(directory)?;
        for (template, asset) in assets {
            let archive = asset
                .pak
                .as_ref()
                .map(|pak| {
                    let filename = format!("{pak}_dir.vpk");
                    Ok::<_, anyhow::Error>(directory.join(relative_path(&filename)?))
                })
                .transpose()?;
            let names = if template.contains("$LANG$") {
                manifest
                    .language
                    .all()
                    .iter()
                    .map(|language| {
                        (
                            template.replace("$LANG$", language),
                            *language != &manifest.language.base,
                        )
                    })
                    .collect()
            } else {
                vec![(template.clone(), false)]
            };
            for (name, optional) in names {
                let output = directory.join(relative_path(&name)?);
                if outputs.insert(output.clone()) {
                    assets_to_fetch.push(Asset {
                        optional,
                        name,
                        output,
                        archive: archive.clone(),
                    });
                }
            }
        }
    }
    Ok(assets_to_fetch)
}

fn open_archive(
    archives: &mut HashMap<PathBuf, Vpk<File>>,
    path: PathBuf,
) -> Result<&mut Vpk<File>> {
    match archives.entry(path) {
        Entry::Occupied(entry) => Ok(entry.into_mut()),
        Entry::Vacant(entry) => {
            let path = entry.key();
            let archive = Vpk::open(path)
                .with_context(|| format!("Failed to open VPK {}", path.display()))?;
            Ok(entry.insert(archive))
        }
    }
}
