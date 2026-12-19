use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, create_dir_all},
    io::{self, Write},
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use indexmap::IndexMap;
use nihongoka_source2_kit::{LocalizationFormat, Repository};
use red_valve::kv1::{Entry, Options, Value};
use serde_saphyr::{LitStr, SerializerOptions};
use tempfile::NamedTempFile;
use tracing::info;

use super::relative_path;

/// Convert base and official target localizations to YAML.
#[derive(Args)]
pub struct Convert {}

impl Convert {
    pub fn run(&self, repository: &Repository) -> Result<()> {
        let manifest = repository.manifest();
        let language = &manifest.language.base;
        let mut outputs = Vec::new();
        let mut missing_translations = Vec::new();
        let mut destinations = HashSet::new();

        for (directory, assets) in &manifest.assets {
            for (source, asset) in assets {
                let Some(translation) = &asset.translate else {
                    continue;
                };
                let (destination, format, root) = translation.settings();

                let game_dir = repository
                    .root()
                    .join("game")
                    .join(relative_path(directory)?);
                let convert = |path: &Path| -> Result<String> {
                    let tokens = read_tokens(path, format, root).with_context(|| {
                        format!("Failed to read localization from {}", path.display())
                    })?;
                    serialize_tokens(&tokens)
                        .with_context(|| format!("Failed to serialize {}", path.display()))
                };
                let input = game_dir.join(relative_path(&source.replace("$LANG$", language))?);
                let translation_dir = repository.root().join("translate");
                let base = destination.replace("$LANG$", language);
                let base = translation_dir.join(relative_path(&base)?);
                register_destination(&mut destinations, &base)?;
                outputs.push((base, convert(&input)?));
                if destination.contains("$LANG$") {
                    for target in manifest
                        .language
                        .targets
                        .iter()
                        .filter(|target| *target != language)
                    {
                        let path = destination.replace("$LANG$", target);
                        let path = translation_dir.join(relative_path(&path)?);
                        register_destination(&mut destinations, &path)?;
                        missing_translations.push(path);

                        if !source.contains("$LANG$") {
                            continue;
                        }
                        let input =
                            game_dir.join(relative_path(&source.replace("$LANG$", target))?);
                        if input.try_exists()? {
                            let official =
                                destination.replace("$LANG$", &format!("{target}_official"));
                            let official = translation_dir.join(relative_path(&official)?);
                            register_destination(&mut destinations, &official)?;
                            outputs.push((official, convert(&input)?));
                        }
                    }
                }
            }
        }

        outputs.sort_by(|(a, _), (b, _)| a.cmp(b));
        for (path, yaml) in outputs {
            write_yaml(&path, &yaml, true)
                .with_context(|| format!("Failed to write {}", path.display()))?;
            info!(path = %path.display(), "Converted localization asset");
        }
        missing_translations.sort();
        for path in missing_translations {
            if write_yaml(&path, "{}\n", false)
                .with_context(|| format!("Failed to initialize {}", path.display()))?
            {
                info!(path = %path.display(), "Created empty target-language translation");
            }
        }
        Ok(())
    }
}

fn register_destination(destinations: &mut HashSet<std::path::PathBuf>, path: &Path) -> Result<()> {
    ensure!(
        destinations.insert(path.to_path_buf()),
        "Duplicate translation destination {}",
        path.display()
    );
    Ok(())
}

fn read_tokens(
    path: &Path,
    format: LocalizationFormat,
    root: Option<&str>,
) -> Result<IndexMap<String, String>> {
    let text = fs::read_to_string(path)?;
    // Some localization files also escape apostrophes. Normalize them before
    // parsing, consuming escape pairs together so literal backslashes survive.
    let mut normalized = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\'') => normalized.push('\''),
                Some(escaped) => {
                    normalized.push(ch);
                    normalized.push(escaped);
                }
                None => normalized.push(ch),
            }
        } else if ch == '\0' {
            // The KV parser rejects NUL before we can skip the affected token.
            normalized.push('\u{0001}');
        } else {
            normalized.push(ch);
        }
    }

    let document = Options {
        escape_sequences: true,
    }
    .parse(&normalized)?;
    let entries = match format {
        LocalizationFormat::LangTokens => {
            block(block(document.entries, root.unwrap_or("lang"))?, "Tokens")?
        }
        LocalizationFormat::FlatTokens => {
            let root = root
                .filter(|root| !root.trim().is_empty())
                .context("translate.root is required for flat-tokens")?;
            block(document.entries, root)?
        }
    };
    let mut tokens = IndexMap::new();
    for entry in entries {
        let Value::String(value) = entry.value else {
            bail!("Expected a string for token {:?}", entry.key);
        };
        tokens.insert(entry.key, value);
    }
    tokens.retain(|_, value| {
        !value
            .chars()
            .any(|ch| ch <= '\u{001f}' && !matches!(ch, '\t' | '\n' | '\r'))
    });
    Ok(tokens)
}

pub(super) fn serialize_tokens(tokens: &IndexMap<String, String>) -> Result<String> {
    if tokens.is_empty() {
        return Ok(serde_saphyr::to_string(tokens)?);
    }

    let mut options = SerializerOptions::default();
    options.min_fold_chars = 0;
    let mut yaml = String::new();
    for (index, (key, value)) in tokens.iter().enumerate() {
        if index > 0 {
            yaml.push('\n');
        }
        let value = LitStr(value.trim_end_matches(['\r', '\n']));
        let entry = BTreeMap::from([(key, value)]);
        serde_saphyr::to_fmt_writer_with_options(&mut yaml, &entry, options.clone())?;
    }
    Ok(yaml)
}

fn block(entries: Vec<Entry>, name: &str) -> Result<Vec<Entry>> {
    match entries
        .into_iter()
        .find(|entry| entry.key.eq_ignore_ascii_case(name))
    {
        Some(Entry {
            value: Value::Block(entries),
            ..
        }) => Ok(entries),
        _ => bail!("Missing {name:?} block"),
    }
}

pub(super) fn write_yaml(path: &Path, yaml: &str, overwrite: bool) -> Result<bool> {
    if !overwrite && path.try_exists()? {
        return Ok(false);
    }
    let parent = path
        .parent()
        .context("Translation file has no parent directory")?;
    create_dir_all(parent)?;
    let mut output = NamedTempFile::new_in(parent)?;
    output.write_all(yaml.as_bytes())?;
    if overwrite {
        output.persist(path)?;
    } else {
        match output.persist_noclobber(path) {
            Ok(_) => {}
            Err(err) if err.error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
            Err(err) => return Err(err.into()),
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refreshes_official_targets_without_overwriting_translations() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join(".nihongoka.yaml"),
            r#"
appid: 570
language: {base: english, targets: [japanese, french]}
assets:
  dota:
    dota_$LANG$.txt: {translate: main/dota_$LANG$.yaml}
"#,
        )?;
        let game = root.join("game/dota");
        create_dir_all(&game)?;
        fs::write(
            game.join("dota_english.txt"),
            r#"lang { Tokens { "A" "Hello" } }"#,
        )?;
        let input = game.join("dota_japanese.txt");
        let output = root.join("translate/main");
        let repo = Repository::load(root.to_owned())?;
        for value in ["公式", "更新"] {
            fs::write(&input, format!(r#"lang {{ Tokens {{ "A" "{value}" }} }}"#))?;
            Convert {}.run(&repo)?;
            let yaml = fs::read_to_string(output.join("dota_japanese_official.yaml"))?;
            assert_eq!(
                serde_saphyr::from_str::<BTreeMap<String, String>>(&yaml)?["A"],
                value
            );
            let manual = output.join("dota_japanese.yaml");
            if value == "公式" {
                assert_eq!(fs::read_to_string(&manual)?, "{}\n");
                fs::write(&manual, "A: 手動")?;
            }
            assert_eq!(fs::read_to_string(manual)?, "A: 手動");
        }
        assert!(output.join("dota_french.yaml").exists());
        assert!(!output.join("dota_french_official.yaml").exists());
        assert!(!output.join("dota_english_official.yaml").exists());
        Ok(())
    }

    #[test]
    fn separates_tokens_and_skips_values_with_control_characters() -> Result<()> {
        let mut input = NamedTempFile::new()?;
        input.write_all(b"\xef\xbb\xbf")?;
        input.write_all(
            b"lang { Tokens {
                \"Z\" \"text\"
                \"B\" \"text\\n\"
                \"A\" \"line 1\\nline 2\\n\"
                \"CrLf\" \"line 1\\r\\nline 2\"
                \"Tab\" \"text\\t\"
                \"SkipNul\" \"a\0b\"
                \"SkipControl\" \"a\x1fb\"
                \"Blank\" \"\\n\"
                \"Empty\" \"\"
                \"Indented\" \"  text\\n\"
            } }",
        )?;

        let yaml = serialize_tokens(&read_tokens(
            input.path(),
            LocalizationFormat::LangTokens,
            None,
        )?)?;
        assert!(yaml.starts_with("Z: |-\n  text\n\nB: |-\n  text\n\nA: |-\n"));
        assert!(yaml.contains("\nEmpty: |-\n"));

        let tokens: IndexMap<String, String> = serde_saphyr::from_str(&yaml)?;
        let tokens: Vec<_> = tokens
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        assert_eq!(
            tokens,
            [
                ("Z", "text"),
                ("B", "text"),
                ("A", "line 1\nline 2"),
                ("CrLf", "line 1\r\nline 2"),
                ("Tab", "text\t"),
                ("Blank", ""),
                ("Empty", ""),
                ("Indented", "  text"),
            ]
        );
        Ok(())
    }

    #[test]
    fn converts_flat_token_blocks_in_source_order() -> Result<()> {
        for root in ["addon", "dota", "custom_tokens"] {
            let translation: nihongoka_source2_kit::ManifestTranslation = serde_saphyr::from_str(
                &format!("path: tokens.yaml\nformat: flat-tokens\nroot: {root}\n"),
            )?;
            let (_, format, configured_root) = translation.settings();
            let mut input = NamedTempFile::new()?;
            write!(
                input,
                "\"{root}\"\r\n{{\r\n\"Z\" \"first\r\nline\"\r\n\"A\" \"second\"\r\n}}\r\n"
            )?;
            let yaml = serialize_tokens(&read_tokens(input.path(), format, configured_root)?)?;
            let tokens: IndexMap<String, String> = serde_saphyr::from_str(&yaml)?;
            assert_eq!(
                tokens.into_iter().collect::<Vec<_>>(),
                [
                    ("Z".into(), "first\r\nline".into()),
                    ("A".into(), "second".into())
                ]
            );
        }
        Ok(())
    }
}
