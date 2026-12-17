use std::{
    collections::{HashMap, hash_map::Entry},
    fs::{File, create_dir_all},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, Result, bail};
use indexmap::IndexMap;
use tracing::debug;

use super::Manifest;

pub struct Repository {
    root: PathBuf,
    manifest: Manifest,
    paths_by_key: HashMap<String, PathBuf>,
}

impl Repository {
    pub fn load(root: PathBuf) -> Result<Self> {
        let manifest = Manifest::load(&root.join(".nihongoka.yaml"))?;
        let mut paths_by_key = HashMap::new();

        for (directory, assets) in &manifest.assets {
            for (path, asset) in assets {
                let Some(key) = &asset.key else {
                    continue;
                };
                let path = Path::new(directory).join(path);

                match paths_by_key.entry(key.clone()) {
                    Entry::Vacant(entry) => {
                        entry.insert(path);
                    }
                    Entry::Occupied(entry) => {
                        bail!(
                            "Duplicate asset key {key:?} for {} and {}",
                            entry.get().display(),
                            path.display()
                        );
                    }
                }
            }
        }

        debug!(
            appid = manifest.appid,
            assets = paths_by_key.len(),
            base_language = %manifest.language.base,
            target_languages = ?manifest.language.targets,
            "Loaded repository manifest"
        );

        Ok(Self {
            root,
            manifest,
            paths_by_key,
        })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn open_asset_json_from_key(
        &self,
        key: &str,
        language: Option<&str>,
    ) -> Result<IndexMap<String, String>> {
        let path = self.get_path_from_key(key, language, Some("json"))?;
        let file = self.open_asset(path)?;
        let reader = BufReader::new(file);

        let data: IndexMap<String, String> = serde_json::from_reader(reader)
            .with_context(|| format!("Failed to parse JSON for asset {key:?} ({language:?})"))?;
        debug!(asset = key, language = ?language, entries = data.len(), "Loaded JSON asset");
        Ok(data)
    }

    pub fn write_asset_json_from_key(
        &self,
        key: &str,
        language: Option<&str>,
        data: &IndexMap<String, String>,
    ) -> Result<()> {
        let path = self.get_path_from_key(key, language, Some("json"))?;
        let file = self.create_asset(path)?;
        let mut writer = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut writer, data)?;
        writer.flush()?;
        Ok(())
    }

    fn create_file(&self, path: PathBuf) -> Result<File> {
        let path = self.root.join(path);
        debug!(path = %path.display(), "Opening asset file for writing");
        File::create(&path).with_context(|| format!("Failed to create file {}", path.display()))
    }

    fn open_file(&self, path: PathBuf) -> Result<File> {
        let path = self.root.join(path);
        debug!(path = %path.display(), "Opening asset file for reading");
        File::open(&path).with_context(|| format!("Failed to open asset {}", path.display()))
    }

    fn create_translation(&self, key: &str, language: Option<&str>) -> Result<File> {
        let path = self.get_path_from_key(key, language, Some("yaml"))?;
        let path = self.root.join("translation").join(path);
        self.create_file(path)
    }

    pub fn copy_game_file(&self, path: &Path, reader: &mut impl Read) -> Result<()> {
        let path = self.root.join("game").join(path);
        let parent = path.parent().context("Game file has no parent directory")?;
        create_dir_all(parent)
            .with_context(|| format!("Failed to create directory {}", parent.display()))?;
        let mut output = File::create(&path)
            .with_context(|| format!("Failed to create {}", path.display()))?;
        io::copy(reader, &mut output)
            .with_context(|| format!("Failed to copy to {}", path.display()))?;
        Ok(())
    }

    fn create_asset(&self, path: PathBuf) -> Result<File> {
        let path = self.root.join("content").join(path);
        File::create(&path).with_context(|| format!("Failed to create asset {}", path.display()))
    }

    fn open_asset(&self, path: PathBuf) -> Result<File> {
        let path = self.root.join("content").join(path);
        debug!(path = %path.display(), "Opening asset file for reading");
        File::open(&path).with_context(|| format!("Failed to open asset {}", path.display()))
    }

    fn get_path_from_key(
        &self,
        key: &str,
        language: Option<&str>,
        ext: Option<&str>,
    ) -> Result<PathBuf> {
        let template = self
            .paths_by_key
            .get(key)
            .with_context(|| format!("Unknown asset key {key:?}"))?;
        let language = language.unwrap_or(&self.manifest.language.base);
        let name = template.to_string_lossy().replace("$LANG$", language);
        let mut path = PathBuf::from(name);
        if let Some(ext) = ext {
            path.add_extension(ext);
        }
        Ok(path)
    }
}
