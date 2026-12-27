use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};

pub mod config;

// Layout of a workspace, relative to its root directory.
const CONFIG_DIRECTORY: &str = ".claudestine";
const CONFIG_FILE: &str = ".claudestine/config.toml";
/// Optional personal overrides, not checked in.
const LOCAL_CONFIG_FILE: &str = ".claudestine/config.local.toml";
const GITIGNORE_FILE: &str = ".claudestine/.gitignore";
const DEFAULT_DOCKERFILE: &str = ".claudestine/Dockerfile";
const ISOLATES_FILE: &str = ".claudestine/isolates";
const CLAUDESTINE_MD: &str = ".claudestine/CLAUDESTINE.md";

/// Where the workspace is mounted in the container if `mount_path` isn't configured.
const DEFAULT_MOUNT_PATH: &str = "/usr/src/claudestine";

pub struct Workspace {
    directory: PathBuf,
    cache_key: String,
    pub config: config::Config,
}

impl Workspace {
    /// Opens an already initialized workspace rooted at `path`.
    pub fn new(path: PathBuf) -> Result<Self> {
        if !Self::is_initialized(&path) {
            bail!(
                "Claudestine isn't initialized in {}. Run `claudestine init` first.",
                path.display()
            );
        }
        let path = path
            .canonicalize()
            .with_context(|| format!("Couldn't resolve {}", path.display()))?;
        let config = config::Config::load(&path.join(CONFIG_FILE), &path.join(LOCAL_CONFIG_FILE))?;
        let mut workspace = Self {
            directory: path,
            cache_key: String::new(),
            config,
        };
        workspace.cache_key = workspace.compute_cache_key()?;
        Ok(workspace)
    }

    /// Scaffolds `.claudestine/` under `path` and opens the resulting workspace.
    ///
    /// Existing files are kept, so running it again only adds files that are missing
    /// (e.g. ones introduced by a newer claudestine version). With `force`, the whole
    /// config directory is recreated from scratch, except for the local config: it isn't
    /// checked in, so it couldn't be recovered.
    pub fn init(path: PathBuf, force: bool) -> Result<Self> {
        let config_directory = path.join(CONFIG_DIRECTORY);
        if force && config_directory.exists() {
            clear_directory_except(&config_directory, &path.join(LOCAL_CONFIG_FILE))
                .with_context(|| format!("Couldn't clear {}", config_directory.display()))?;
        }
        fs::create_dir_all(&config_directory)
            .with_context(|| format!("Couldn't create {}", config_directory.display()))?;

        let identifier = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("workspace");
        let config = format!(
            "# Personal overrides go into config.local.toml (same keys, ignored by git).\n\
             workspace_identifier = {}\n\
             ignore_files = []\n\
             include_claudestine_assets = false\n\
             \n\
             # Where the workspace is mounted in the container. Claude keeps its memory and\n\
             # session history per path, so it should be unique to the project.\n\
             mount_path = \"/usr/src/{}\"\n\
             \n\
             # Files the Dockerfile copies in, changing one rebuilds the image:\n\
             # build_files = [\"mise.toml\"]\n\
             \n\
             # Extra host paths to mount into the container, like docker compose volumes:\n\
             # custom_mappings = [\n\
             #     \"~/.ssh:/root/.ssh:ro\",\n\
             #     {{ host = \"../shared\", mapped = \"/shared\", readonly = true }},\n\
             # ]\n",
            toml::Value::String(identifier.to_string()),
            sanitize_identifier(identifier)
        );
        write_if_not_exists(&path.join(CONFIG_FILE), config.as_bytes())?;
        write_if_not_exists(
            &path.join(DEFAULT_DOCKERFILE),
            include_bytes!("../../assets/Dockerfile"),
        )?;
        write_if_not_exists(
            &path.join(CLAUDESTINE_MD),
            include_bytes!("../../assets/CLAUDESTINE.md"),
        )?;
        write_if_not_exists(&path.join(ISOLATES_FILE), b"\n")?;
        write_if_not_exists(
            &path.join(GITIGNORE_FILE),
            include_bytes!("../../assets/gitignore"),
        )?;

        Self::new(path)
    }

    fn is_initialized(path: &Path) -> bool {
        path.join(CONFIG_DIRECTORY).is_dir() && path.join(CONFIG_FILE).is_file()
    }

    /// Absolute path of the workspace root.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Absolute path in the container the workspace is mounted at.
    pub fn mount_path(&self) -> &Path {
        Path::new(
            self.config
                .mount_path
                .as_deref()
                .unwrap_or(DEFAULT_MOUNT_PATH),
        )
    }

    pub fn identifier(&self) -> String {
        sanitize_identifier(&self.config.workspace_identifier)
    }

    /// Hash over the claudestine version and the files that influence the image.
    /// Computed once when the workspace is opened.
    pub fn cache_key(&self) -> &str {
        &self.cache_key
    }

    /// Short hash of the absolute workspace path. Tells apart several checkouts sharing
    /// one identifier. Not part of the cache key, so that they can share an image.
    pub fn path_hash(&self) -> String {
        let path = self.directory.as_os_str().as_encoded_bytes();
        blake3::hash(path).to_hex()[..8].to_string()
    }

    /// Absolute path of the Dockerfile to build.
    pub fn resolved_dockerfile_path(&self) -> PathBuf {
        self.directory.join(self.relative_dockerfile_path())
    }

    /// Absolute paths of all ignore files, including the isolates file.
    pub fn ignore_files(&self) -> Vec<PathBuf> {
        self.relative_ignore_files()
            .into_iter()
            .map(|path| self.directory.join(path))
            .collect()
    }

    /// Resolves a host path from the config: `~` expands to the home directory and
    /// relative paths are taken relative to the workspace root. The path must exist,
    /// otherwise docker would silently create it as a root-owned directory.
    pub fn resolve_host_path(&self, path: &str) -> Result<PathBuf> {
        let expanded = if path == "~" || path.starts_with("~/") {
            let Some(home) = std::env::home_dir() else {
                bail!("Couldn't expand `~` in {}: no home directory found", path);
            };
            home.join(path.trim_start_matches('~').trim_start_matches('/'))
        } else {
            PathBuf::from(path)
        };
        let absolute = self.directory.join(expanded);
        absolute
            .canonicalize()
            .with_context(|| format!("Host path {} doesn't exist", absolute.display()))
    }

    /// The configured Dockerfile if it exists, the default one otherwise.
    fn relative_dockerfile_path(&self) -> PathBuf {
        match &self.config.dockerfile_path {
            Some(path) if self.directory.join(path).exists() => PathBuf::from(path),
            _ => PathBuf::from(DEFAULT_DOCKERFILE),
        }
    }

    fn relative_ignore_files(&self) -> Vec<PathBuf> {
        self.config
            .ignore_files
            .iter()
            .map(PathBuf::from)
            .chain(std::iter::once(PathBuf::from(ISOLATES_FILE)))
            .collect()
    }

    fn compute_cache_key(&self) -> Result<String> {
        // Relative paths are hashed so the key doesn't depend on where the
        // workspace is checked out.
        let local_config = Some(PathBuf::from(LOCAL_CONFIG_FILE))
            .filter(|path| self.directory.join(path).exists());
        let paths = [self.relative_dockerfile_path(), PathBuf::from(CONFIG_FILE)]
            .into_iter()
            .chain(local_config)
            .chain(self.relative_ignore_files())
            .chain(self.config.build_files.iter().map(PathBuf::from));
        let mut hasher = blake3::Hasher::new();
        // A new claudestine version may build or start the container differently.
        let version = env!("CARGO_PKG_VERSION");
        hasher.update(&(version.len() as u64).to_le_bytes());
        hasher.update(version.as_bytes());
        for path in paths {
            let absolute = self.directory.join(&path);
            let content = fs::read(&absolute)
                .with_context(|| format!("Couldn't read {}", absolute.display()))?;
            hasher.update(path.as_os_str().as_encoded_bytes());
            hasher.update(&(content.len() as u64).to_le_bytes());
            hasher.update(&content);
        }
        Ok(hasher.finalize().to_hex()[..16].to_string())
    }
}

fn sanitize_identifier(identifier: &str) -> String {
    identifier
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect()
}

fn clear_directory_except(directory: &Path, keep: &Path) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if path == keep {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn write_if_not_exists(path: &Path, content: &[u8]) -> Result<()> {
    if !path.exists() {
        fs::write(path, content).with_context(|| format!("Couldn't write {}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, path: &str, content: &str) {
        fs::write(root.join(path), content).unwrap();
    }

    fn cache_key(root: &Path) -> String {
        let workspace = Workspace::new(root.to_path_buf()).unwrap();
        workspace.cache_key().to_owned()
    }

    #[test]
    fn cache_key_follows_everything_that_influences_the_image() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        Workspace::init(root.to_path_buf(), false).unwrap();
        write(root, "mise.toml", "1");
        let config = "workspace_identifier = \"a\"\nignore_files = []\n";
        let with_build_file = format!("{config}build_files = [\"mise.toml\"]\n");

        let mut last = cache_key(root);
        for (path, content) in [
            (CONFIG_FILE, with_build_file.as_str()),
            (LOCAL_CONFIG_FILE, "ignore_files = []"),
            (DEFAULT_DOCKERFILE, "FROM scratch"),
            (ISOLATES_FILE, ".env"),
            ("mise.toml", "2"),
        ] {
            write(root, path, content);
            let key = cache_key(root);
            assert_ne!(key, last, "{path} should change the key");
            assert_eq!(key, cache_key(root), "the key should be stable");
            last = key;
        }

        write(root, "unrelated", "");
        assert_eq!(cache_key(root), last);
    }

    #[test]
    fn missing_build_file_is_named_in_the_error() {
        let root = tempfile::tempdir().unwrap();
        Workspace::init(root.path().to_path_buf(), false).unwrap();
        write(
            root.path(),
            CONFIG_FILE,
            "workspace_identifier = \"a\"\nignore_files = []\nbuild_files = [\"gone.toml\"]",
        );
        let error = Workspace::new(root.path().to_path_buf()).err().unwrap();
        assert!(format!("{error:#}").contains("gone.toml"), "{error:#}");
    }

    #[test]
    fn requires_an_initialized_workspace() {
        let root = tempfile::tempdir().unwrap();
        let error = Workspace::new(root.path().to_path_buf()).err().unwrap();
        assert!(error.to_string().contains("claudestine init"), "{error}");
    }

    #[test]
    fn init_keeps_existing_files_unless_forced() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
        Workspace::init(root.to_path_buf(), false).unwrap();
        write(root, ISOLATES_FILE, ".env");
        write(root, LOCAL_CONFIG_FILE, "# mine");
        fs::remove_file(root.join(GITIGNORE_FILE)).unwrap();

        Workspace::init(root.to_path_buf(), false).unwrap();
        assert_eq!(read(ISOLATES_FILE), ".env");
        assert!(root.join(GITIGNORE_FILE).exists());

        Workspace::init(root.to_path_buf(), true).unwrap();
        assert_eq!(read(ISOLATES_FILE), "\n");
        assert_eq!(read(LOCAL_CONFIG_FILE), "# mine");
    }

    #[test]
    fn init_escapes_the_directory_name() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("my \"quoted\" app");
        fs::create_dir(&directory).unwrap();
        let workspace = Workspace::init(directory, false).unwrap();
        assert_eq!(workspace.config.workspace_identifier, "my \"quoted\" app");
        assert_eq!(workspace.identifier(), "my__quoted__app");
        assert_eq!(
            workspace.mount_path(),
            Path::new("/usr/src/my__quoted__app")
        );
    }

    #[test]
    fn resolves_host_paths() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("app");
        fs::create_dir(&directory).unwrap();
        fs::create_dir(root.path().join("shared")).unwrap();
        let workspace = Workspace::init(directory, false).unwrap();

        let home = std::env::home_dir().unwrap().canonicalize().unwrap();
        assert_eq!(workspace.resolve_host_path("~").unwrap(), home);
        assert_eq!(
            workspace.resolve_host_path("../shared").unwrap(),
            root.path().join("shared").canonicalize().unwrap()
        );
        assert!(workspace.resolve_host_path("../missing").is_err());
    }
}
