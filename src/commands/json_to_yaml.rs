use std::{fs::File, io::BufReader, path::PathBuf};

use anyhow::{Context, Result};
use clap::Args;
use indexmap::IndexMap;
use tracing::warn;

use super::convert::{serialize_tokens, write_yaml};

/// Convert a JSON translation map to YAML.
#[derive(Args)]
pub struct JsonToYaml {
    /// Input JSON file containing string keys and values.
    input: PathBuf,
    /// Destination YAML file.
    #[arg(short, long)]
    output: PathBuf,
    /// Follow this YAML file's key order and warn about skipped unknown keys.
    #[arg(short, long)]
    base: Option<PathBuf>,
}

impl JsonToYaml {
    pub fn run(&self) -> Result<()> {
        let input = File::open(&self.input)
            .with_context(|| format!("Failed to open {}", self.input.display()))?;
        let mut tokens: IndexMap<String, String> =
            serde_json::from_reader(BufReader::new(input))
                .with_context(|| format!("Failed to parse {}", self.input.display()))?;

        if let Some(path) = &self.base {
            let file =
                File::open(path).with_context(|| format!("Failed to open {}", path.display()))?;
            let base: IndexMap<String, String> = serde_saphyr::from_reader(file)
                .with_context(|| format!("Failed to parse {}", path.display()))?;
            let mut ordered = IndexMap::new();
            for key in base.into_keys() {
                if let Some(value) = tokens.swap_remove(&key) {
                    ordered.insert(key, value);
                }
            }
            for key in tokens.keys() {
                warn!(base = %path.display(), ?key, "Skipping key missing from base YAML");
            }
            tokens = ordered;
        }

        let yaml = serialize_tokens(&tokens)?;
        write_yaml(&self.output, &yaml, true)
            .with_context(|| format!("Failed to write {}", self.output.display()))?;
        Ok(())
    }
}
