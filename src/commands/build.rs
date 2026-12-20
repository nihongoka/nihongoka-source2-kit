use std::{
    collections::BTreeMap,
    fs::File,
    io::{Cursor, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use clap::Args;
use indexmap::IndexMap;
use nihongoka_source2_kit::{LocalizationFormat, Repository};
use red_valve::{
    kv1::{Entry, Kv1, Value},
    vpk::Vpk,
};
use tempfile::NamedTempFile;
use tracing::info;
use zip::{ZipWriter, write::SimpleFileOptions};

use super::relative_path;

/// Package translated localization files into a game/ ZIP.
#[derive(Args)]
pub struct Build {
    /// Target language from .nihongoka.yaml.
    #[arg(short, long)]
    language: String,
    /// Destination ZIP file.
    #[arg(short, long)]
    output: PathBuf,
}

impl Build {
    pub fn run(&self, repository: &Repository) -> Result<()> {
        let manifest = repository.manifest();
        let language = &self.language;
        ensure!(
            manifest.language.targets.contains(language) && language != &manifest.language.base,
            "Unknown target language {language:?}"
        );
        let mut packages = BTreeMap::<String, Vpk>::new();
        let mut files = BTreeMap::new();
        for (directory, assets) in &manifest.assets {
            for (source, asset) in assets {
                let Some(translation) = &asset.translate else {
                    continue;
                };
                if translation.is_draft() {
                    continue;
                }
                let (template, format, root) = translation.settings();
                // convert writes the base language to paths without a placeholder.
                if !template.contains("$LANG$") {
                    continue;
                }
                let path = repository
                    .root()
                    .join("translate")
                    .join(relative_path(&template.replace("$LANG$", language))?);
                if !path.try_exists()? {
                    continue;
                }
                let tokens: IndexMap<String, String> =
                    serde_saphyr::from_reader(File::open(&path)?)
                        .with_context(|| format!("Failed to parse {}", path.display()))?;
                if tokens.is_empty() {
                    continue;
                }
                let data = localization(tokens, format, root, language)
                    .with_context(|| format!("Failed to build {}", path.display()))?;
                let name = source.replace("$LANG$", language);
                check_path(&name)?;
                if let Some(pak) = &asset.pak {
                    let archive = format!("game/{directory}_{language}/{pak}_dir.vpk");
                    check_path(&archive)?;
                    let package = packages.entry(archive).or_default();
                    ensure!(
                        !package.entries().contains_key(&name),
                        "Duplicate VPK path {name}"
                    );
                    package.set_file(name, Cursor::new(data))?;
                } else {
                    let target = format!("game/{directory}/{name}");
                    check_path(&target)?;
                    ensure!(
                        files.insert(target.clone(), data).is_none(),
                        "Duplicate ZIP path {target}"
                    );
                }
            }
        }

        let parent = self
            .output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = NamedTempFile::new_in(parent)?;
        let mut zip = ZipWriter::new(temp.as_file_mut());
        zip.add_directory("game/", SimpleFileOptions::default())?;
        for (name, data) in files {
            zip.start_file(name, SimpleFileOptions::default())?;
            zip.write_all(&data)?;
        }
        for (name, mut package) in packages {
            zip.start_file(name, SimpleFileOptions::default())?;
            package.write(&mut zip)?;
        }
        zip.finish()?;
        temp.persist(&self.output)?;
        info!(path = %self.output.display(), %language, "Built localization ZIP");
        Ok(())
    }
}

fn check_path(path: &str) -> Result<()> {
    relative_path(path)?;
    ensure!(
        !path.contains(['\\', '\0', ':']),
        "Invalid archive path {path:?}"
    );
    Ok(())
}

fn localization(
    tokens: IndexMap<String, String>,
    format: LocalizationFormat,
    root: Option<&str>,
    language: &str,
) -> Result<Vec<u8>> {
    let entries = tokens
        .into_iter()
        .map(|(key, value)| Entry {
            key,
            value: Value::String(value),
        })
        .collect();
    let (root, children) = match format {
        LocalizationFormat::LangTokens => (
            root.unwrap_or("lang"),
            vec![
                Entry {
                    key: "Language".into(),
                    value: Value::String(language.into()),
                },
                Entry {
                    key: "Tokens".into(),
                    value: Value::Block(entries),
                },
            ],
        ),
        LocalizationFormat::FlatTokens => (
            root.filter(|r| !r.trim().is_empty())
                .context("translate.root is required for flat-tokens")?,
            entries,
        ),
    };
    let document = Kv1 {
        entries: vec![Entry {
            key: root.into(),
            value: Value::Block(children),
        }],
    };
    let mut data = Vec::from(b"\xef\xbb\xbf");
    document.write(&mut data)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Read};

    #[test]
    fn packages_only_translated_tokens() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join(".nihongoka.yaml"),
            r#"
appid: 570
language: {base: english, targets: [japanese]}
assets:
  dota:
    resource/a_$LANG$.txt: {pak: pak01, translate: a_$LANG$.yaml}
    resource/b_$LANG$.txt: {pak: pak01, translate: b_$LANG$.yaml}
    resource/c_$LANG$.txt: {pak: pak01, translate: c_$LANG$.yaml}
    resource/d_$LANG$.txt: {pak: pak01, translate: shared.yaml}
    resource/draft_$LANG$.txt: {pak: pak01, translate: {path: draft_$LANG$.yaml, draft: true}}
    resource/loose_$LANG$.txt: {translate: {path: draft_$LANG$.yaml, draft: true}}
  dota_addons/demo:
    resource/addon_$LANG$.txt:
      translate: {path: addon_$LANG$.yaml, format: flat-tokens, root: demo}
"#,
        )?;
        let translations = root.join("translate");
        fs::create_dir(&translations)?;
        fs::write(translations.join("a_english.yaml"), "Missing: English")?;
        fs::write(translations.join("a_japanese.yaml"), "Hello: こんにちは")?;
        fs::write(translations.join("b_japanese.yaml"), "{}")?;
        fs::write(translations.join("shared.yaml"), "Shared: English")?;
        fs::write(translations.join("draft_japanese.yaml"), "Draft: 下書き")?;
        fs::write(translations.join("addon_japanese.yaml"), "Play: 開始")?;
        let build = Build {
            language: "japanese".into(),
            output: root.join("test.zip"),
        };
        build.run(&Repository::load(root.into())?)?;
        let mut zip = zip::ZipArchive::new(File::open(build.output)?)?;
        assert_eq!(zip.len(), 3);
        let loose = Kv1::read(zip.by_name("game/dota_addons/demo/resource/addon_japanese.txt")?)?;
        assert_eq!(loose, Kv1::parse("demo { Play 開始 }")?);
        let mut bytes = Vec::new();
        zip.by_name("game/dota_japanese/pak01_dir.vpk")?
            .read_to_end(&mut bytes)?;
        let mut package = Vpk::read(Cursor::new(bytes))?;
        assert_eq!(package.entries().len(), 1);
        let packed = Kv1::read(package.read_file("resource/a_japanese.txt")?)?;
        assert_eq!(
            packed,
            Kv1::parse("lang { Language japanese Tokens { Hello こんにちは } }")?
        );
        Ok(())
    }
}
