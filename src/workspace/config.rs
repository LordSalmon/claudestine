use std::{fs, path::Path};

use anyhow::{Context, Result};
use log::debug;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct CustomMapping {
    host: String,
    mapped: String,
    readonly: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct Config {
    pub workspace_identifier: String,
    pub ignore_files: Vec<String>,
    pub dockerfile_path: Option<String>,
    pub include_claudestine_assets: Option<bool>,
    pub custom_mappings: Option<Vec<CustomMapping>>,
}

impl Config {
    pub fn pretty_print(&self) {
        debug!("{:#?}", self);
    }

    pub fn parse(path: &Path) -> Result<Self> {
        let file_content = fs::read_to_string(path)
            .with_context(|| format!("Couldn't read the config file {}", path.display()))?;
        toml::from_str(&file_content)
            .with_context(|| format!("Couldn't parse the config file {}", path.display()))
    }
}
