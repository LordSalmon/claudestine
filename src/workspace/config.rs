use std::{env::current_dir, fs, path::PathBuf};

use anyhow::{Result, anyhow, ensure};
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

    pub fn default() -> Self {
        let current_folder = current_dir()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        Self {
            workspace_identifier: current_folder,
            dockerfile_path: None,
            ignore_files: Vec::new(),
            include_claudestine_assets: Some(false),
            custom_mappings: Some(Vec::new()),
        }
    }

    pub fn parse(path: &PathBuf) -> Result<Self> {
        ensure!(path.exists(), "Config file doesn't exist.");
        let file_content = fs::read_to_string(path)
            .map_err(|_| anyhow!("Couldn't read the config file."))
            .unwrap();
        let toml_config = toml::from_str(&file_content)
            .map_err(|e| anyhow!("Couldn't parse config file {:?}", e))
            .unwrap();
        Ok(toml_config)
    }
}
