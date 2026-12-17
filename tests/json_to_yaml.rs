use std::{fs, process::Command};

#[test]
fn converts_with_and_without_base_outside_repository() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("input.json"),
        r#"{"A":"甲","Extra":"旧","Z":"乙"}"#,
    )?;
    fs::write(
        root.join("base.yaml"),
        "Z: last\nAbsent: missing\nA: first\n",
    )?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_nihongoka-source2-kit"));
    command
        .current_dir(root)
        .args(["json-to-yaml", "input.json", "-o", "out.yaml"]);
    let output = root.join("out.yaml");
    assert!(command.output()?.status.success());
    assert_eq!(
        fs::read_to_string(&output)?,
        "A: |-\n  甲\n\nExtra: |-\n  旧\n\nZ: |-\n  乙\n"
    );

    let result = command.args(["--base", "base.yaml"]).output()?;
    assert!(result.status.success(), "{result:?}");
    let stderr = String::from_utf8(result.stderr)?;
    assert!(stderr.contains("WARN") && stderr.contains("Extra"));
    assert_eq!(fs::read_to_string(output)?, "Z: |-\n  乙\n\nA: |-\n  甲\n");
    Ok(())
}
