use std::{collections::HashMap, fs::File, path::Path};

use anyhow::{Context, Result};
use serde::Deserialize;
use tracing::debug;
use tracing_subscriber::filter::targets::Iter;

#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub appid: i64,
    pub assets: ManifestAssets,
    pub language: ManifestLanguage,
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Self> {
        debug!(path = %path.display(), "Reading manifest");
        let file = File::open(path)
            .with_context(|| format!("Failed to open manifest at {}", path.display()))?;

        serde_saphyr::from_reader(file)
            .with_context(|| format!("Failed to parse manifest at {}", path.display()))
    }
}

pub type ManifestAssets = HashMap<String, HashMap<String, ManifestAsset>>;

#[derive(Debug, Deserialize)]
pub struct ManifestAsset {
    pub key: Option<String>,
    pub pak: Option<String>,
    pub translate: Option<ManifestTranslation>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum ManifestTranslation {
    Path(String),
    Config {
        path: String,
        #[serde(default)]
        format: LocalizationFormat,
        root: Option<String>,
        #[serde(default)]
        draft: bool,
    },
}

impl ManifestTranslation {
    pub fn is_draft(&self) -> bool {
        matches!(self, Self::Config { draft: true, .. })
    }

    pub fn settings(&self) -> (&str, LocalizationFormat, Option<&str>) {
        match self {
            Self::Path(path) => (path, LocalizationFormat::default(), None),
            Self::Config {
                path, format, root, ..
            } => (path, *format, root.as_deref()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LocalizationFormat {
    #[default]
    LangTokens,
    FlatTokens,
}

#[derive(Debug, Deserialize)]
pub struct ManifestLanguage {
    pub base: String,
    pub targets: Vec<String>,
}

impl ManifestLanguage {
    pub fn all(&self) -> Vec<&String> {
        self.targets.iter().chain([&self.base]).collect()
    }
}
