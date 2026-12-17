use red_valve::vpk::Vpk;
use std::{fs, io::Cursor, process::Command};

#[test]
fn missing_translations_warn_but_base_and_shared_files_are_required() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::write(
        root.join(".nihongoka.yaml"),
        r#"
appid: 570
language: {base: english, targets: [japanese]}
assets:
  dota:
    loose_$LANG$.txt: {}
    packed_$LANG$.txt: {pak: pak01}
    steam.inf: {}
"#,
    )?;
    let source = root.join("raw/game/dota");
    fs::create_dir_all(&source)?;
    fs::write(source.join("steam.inf"), "version")?;
    fs::write(source.join("loose_english.txt"), "loose")?;
    let mut package = Vpk::new();
    package.set_file("packed_english.txt", Cursor::new(b"packed"))?;
    let archive = source.join("pak01_dir.vpk");
    package.write(fs::File::create(&archive)?)?;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nihongoka-source2-kit"));
    cmd.current_dir(root)
        .args(["fetch", "raw", "--skip-download"]);
    let result = cmd.output()?;
    let log = String::from_utf8(result.stderr)?;
    assert!(result.status.success(), "{log}");
    for name in ["loose_japanese.txt", "packed_japanese.txt"] {
        assert!(
            log.lines()
                .any(|line| line.contains("WARN") && line.contains(name)),
            "{log}"
        );
    }
    assert_eq!(
        fs::read(root.join("game/dota/packed_english.txt"))?,
        b"packed"
    );
    assert_eq!(
        fs::read(root.join("game/dota/loose_english.txt"))?,
        b"loose"
    );
    for name in ["steam.inf", "loose_english.txt"] {
        fs::remove_file(source.join(name))?;
        assert!(!cmd.output()?.status.success());
        fs::write(source.join(name), "restored")?;
    }
    Vpk::new().write(fs::File::create(archive)?)?;
    assert!(!cmd.output()?.status.success());
    Ok(())
}

#[cfg(unix)]
#[test]
fn selected_download_ignores_stale_translation_missing_from_manifest() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::write(
        root.join(".nihongoka.yaml"),
        r#"
appid: 570
language: {base: english, targets: [japanese]}
assets:
  dota:
    loose_$LANG$.txt: {}
    packed_$LANG$.txt: {pak: pak01}
"#,
    )?;
    let source = root.join("raw/game/dota");
    fs::create_dir_all(&source)?;
    fs::write(source.join("loose_japanese.txt"), "stale")?;
    fs::write(source.join("loose_english.txt"), "base")?;
    let mut package = Vpk::new();
    package.set_file("packed_english.txt", Cursor::new(b"packed"))?;
    package.write(fs::File::create(source.join("pak01_dir.vpk"))?)?;
    let stub = root.join("downloader");
    fs::write(
        &stub,
        r#"#!/bin/sh
if [ "$5" = "-manifest-only" ]; then
    printf '%s\n' '4 0 0 0 game/dota/loose_english.txt' '100 0 0 0 game/dota/pak01_dir.vpk' > "$4/manifest_1_2.txt"
fi
"#,
    )?;
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755))?;
    let result = Command::new(env!("CARGO_BIN_EXE_nihongoka-source2-kit"))
        .current_dir(root)
        .env("NIHONGOKA_STEAM_USERNAME", "anonymous")
        .env("NIHONGOKA_DEPOT_DOWNLOADER", stub)
        .args(["fetch", "raw"])
        .output()?;
    let log = String::from_utf8(result.stderr)?;
    assert!(result.status.success(), "{log}");
    assert_eq!(
        log.matches("Skipping missing target-language asset")
            .count(),
        2
    );
    assert!(!root.join("game/dota/loose_japanese.txt").exists());
    assert!(root.join("game/dota/packed_english.txt").exists());
    Ok(())
}
