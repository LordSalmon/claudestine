use std::{
    fs::{self, create_dir},
    path::{Path, PathBuf},
};

use anyhow::{Result, anyhow};

pub mod config;

pub struct Workspace {
    directory: PathBuf,
    pub config: config::Config,
}

impl Workspace {
    pub fn config_directory() -> PathBuf {
        Path::new(".claudestine").to_path_buf()
    }

    pub fn config_file_path() -> PathBuf {
        Self::config_directory().join("config.toml")
    }

    pub fn default_dockerfile_path() -> PathBuf {
        Self::config_directory().join("Dockerfile")
    }

    pub fn default_isolates_path() -> PathBuf {
        Self::config_directory().join("isolates")
    }

    pub fn claudestine_md_path() -> PathBuf {
        Self::config_directory().join("CLAUDESTINE.md")
    }

    pub fn resolved_dockerfile_path(&self) -> PathBuf {
        if let Some(path) = &self.config.dockerfile_path {
            let path_buf = PathBuf::from(path);
            if path_buf.exists() {
                path_buf
            } else {
                Self::default_dockerfile_path()
            }
        } else {
            Self::default_dockerfile_path()
        }
    }

    pub fn new(path: PathBuf) -> Result<Self> {
        if !Self::has_claudestine_initialized(&path) {
            Err(anyhow!("Claudestine isn't initialized."))
        } else {
            if let Ok(config) = config::Config::parse(&path.join(Self::config_file_path())) {
                Ok(Self {
                    directory: path,
                    config,
                })
            } else {
                Err(anyhow!("Couldn't parse the config file."))
            }
        }
    }

    fn has_claudestine_initialized(path: &PathBuf) -> bool {
        path.join(Self::config_directory()).exists() && path.join(Self::config_file_path()).exists()
    }

    pub fn identifier(&self) -> String {
        self.config
            .workspace_identifier
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect()
    }

    pub fn ignore_files(&self) -> Vec<String> {
        let mut ignore_files = self.config.ignore_files.clone();
        ignore_files.push(Self::default_isolates_path().to_str().unwrap().to_string());
        ignore_files
    }

    pub fn cache_key(&self) -> String {
        let paths = [
            self.resolved_dockerfile_path(),
            Self::config_file_path(),
            Self::default_isolates_path(),
        ]
        .into_iter()
        .chain(self.ignore_files().into_iter().map(PathBuf::from));
        let mut hasher = blake3::Hasher::new();
        for path in paths {
            let content = read_file(self.directory.join(&path));
            hasher.update(&path.as_os_str().as_encoded_bytes());
            hasher.update(&(content.len() as u64).to_le_bytes());
            hasher.update(&content.as_bytes());
        }
        hasher.finalize().to_hex()[..16].to_string()
    }

    pub fn init(&self) -> Result<()> {
        if !Self::config_directory().exists() {
            create_dir(Self::config_directory()).unwrap();
        }
        write_if_not_exists(Self::config_file_path(), {
            let workspace_identifier = self.identifier();
            format!(
                "workspace_identifier = \"{}\"\nignore_files = []\ninclude_claudestine_assets = false",
                workspace_identifier
            )
        });
        write_if_not_exists(
            Self::default_dockerfile_path(),
            String::from_utf8(include_bytes!("../../assets/Dockerfile").to_vec()).unwrap(),
        );
        write_if_not_exists(
            Self::claudestine_md_path(),
            String::from_utf8(include_bytes!("../../assets/CLAUDESTINE.md").to_vec()).unwrap(),
        );
        write_if_not_exists(Self::default_isolates_path(), "\n".to_string());
        Ok(())
    }
}

fn write_if_not_exists(path: PathBuf, content: String) -> Result<()> {
    if !path.exists() {
        fs::write(&path, content)
            .map_err(|_| format!("Couldn't write to file: {}", path.into_string().unwrap()))
            .unwrap()
    }
    Ok(())
}

fn read_file(path: PathBuf) -> String {
    fs::read_to_string(&path)
        .map_err(|_| format!("Couldn't read file {}", path.to_string_lossy()))
        .unwrap()
}
