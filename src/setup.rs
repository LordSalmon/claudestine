use std::{
    env::{consts::OS, home_dir},
    fs,
    path::PathBuf,
};

use anyhow::{Result, bail};
use log::info;

use crate::container::env::credentials_record;

pub fn setup() -> Result<()> {
    if OS != "macos" {
        return Ok(());
    }

    let Ok(Some(keychain_credentials)) = credentials_record() else {
        return Ok(());
    };

    let credentials_path = claude_credentials_path()?;
    if credentials_path.exists() {
        info!("Credentials file already exists. Skipping...");
        return Ok(());
    }

    fs::write(
        credentials_path,
        serde_json::to_string(&keychain_credentials)?,
    )?;
    Ok(())
}

pub fn claude_credentials_path() -> Result<PathBuf> {
    if let Some(home_dir) = home_dir() {
        Ok(home_dir.join(".claude").join(".credentials.json"))
    } else {
        bail!("Couldn't find home dir")
    }
}
