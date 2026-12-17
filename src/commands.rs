mod build;
mod convert;
mod diff;
mod diversion;
mod fetch;
mod json_to_yaml;

use build::Build;
use convert::Convert;
use diff::Diff;
use diversion::Diversion;
use fetch::Fetch;
use json_to_yaml::JsonToYaml;

use clap::Subcommand;
use std::path::{Component, Path};

use anyhow::{Result, ensure};

#[derive(Subcommand)]
pub enum Command {
    Build(Build),
    Convert(Convert),
    Diff(Diff),
    Diversion(Diversion),
    Fetch(Fetch),
    JsonToYaml(JsonToYaml),
}

fn relative_path(value: &str) -> Result<&Path> {
    let path = Path::new(value);
    ensure!(
        !value.is_empty()
            && path
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
        "Expected a relative asset path, got {value:?}"
    );
    Ok(path)
}
