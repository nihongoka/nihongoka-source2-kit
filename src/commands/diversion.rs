use std::{collections::HashSet, io};

use anyhow::{Result, ensure};
use clap::{Args, ValueEnum};
use indexmap::IndexMap;
use nihongoka_source2_kit::Repository;
use tracing::{debug, info};

/// Reuse translations for keys shared by two assets.
#[derive(Args, Debug)]
pub struct Diversion {
    /// Source asset key.
    input: String,
    /// Destination asset key to append translations to.
    output: String,
    #[arg(short, long, value_enum, default_value_t=DiversionMode::Same)]
    mode: DiversionMode,
}

impl Diversion {
    pub fn run(&self, repository: &Repository) -> Result<()> {
        ensure!(
            self.input != self.output,
            "Input and output must be different assets"
        );
        info!(
            input = %self.input,
            output = %self.output,
            mode = ?self.mode,
            "Starting translation diversion"
        );

        let input_base = repository.open_asset_json_from_key(&self.input, None)?;
        let output_base = repository.open_asset_json_from_key(&self.output, None)?;

        let keys: HashSet<&str> = output_base
            .iter()
            .filter_map(|(key, output_text)| {
                let input_text = input_base.get(key)?;
                let matches = match self.mode {
                    DiversionMode::Same => input_text == output_text,
                    DiversionMode::Modified => input_text != output_text,
                    DiversionMode::All => true,
                };

                matches.then_some(key.as_str())
            })
            .collect();
        debug!(
            input_keys = input_base.len(),
            output_keys = output_base.len(),
            eligible_keys = keys.len(),
            "Compared base translations"
        );

        // Prepare every language before writing so a failed read leaves the output intact.
        let mut outputs = Vec::new();
        for target in &repository.manifest().language.targets {
            let source_translations =
                repository.open_asset_json_from_key(&self.input, Some(target))?;
            let mut translations =
                match repository.open_asset_json_from_key(&self.output, Some(target)) {
                    Ok(translations) => translations,
                    Err(err)
                        if err
                            .downcast_ref::<io::Error>()
                            .is_some_and(|err| err.kind() == io::ErrorKind::NotFound) =>
                    {
                        debug!(language = %target, "Destination translation file is missing");
                        IndexMap::new()
                    }
                    Err(err) => return Err(err),
                };

            let original_len = translations.len();
            for (key, translation) in source_translations {
                if keys.contains(key.as_str()) {
                    translations.entry(key).or_insert(translation);
                }
            }
            let added = translations.len() - original_len;
            if added > 0 {
                outputs.push((target.as_str(), translations, added));
            } else {
                debug!(language = %target, "No new translations for language");
            }
        }

        let updated_languages = outputs.len();
        let mut added_translations = 0;
        for (target, translations, added) in outputs {
            repository.write_asset_json_from_key(&self.output, Some(target), &translations)?;
            added_translations += added;
            info!(language = target, added, "Appended translations");
        }
        info!(
            updated_languages,
            added_translations, "Finished translation diversion"
        );

        Ok(())
    }
}

#[derive(Debug, Clone, ValueEnum)]
pub enum DiversionMode {
    /// Reuse translations where the base text is identical.
    Same,
    /// Reuse translations where the base text differs.
    Modified,
    /// Reuse translations for every shared key.
    All,
}
