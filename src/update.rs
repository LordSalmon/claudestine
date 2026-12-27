use std::{
    env::home_dir,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use anyhow::{Context, Result, bail, ensure};
use log::info;

const INSTALL_SCRIPT_URL: &str =
    "https://raw.githubusercontent.com/LordSalmon/claudestine/main/scripts/install.sh";

/// Installs the latest release by running the install script. With `debug`, its output
/// is shown.
pub fn update(debug: bool) -> Result<()> {
    info!("Updating Claudestine...");
    let script = download(INSTALL_SCRIPT_URL).context("Couldn't download the install script")?;
    run_script(&script, debug).context("The install script failed")?;
    let installed = installed_version(&install_path()?)
        .context("The update was installed, but the new version doesn't run")?;
    info!(
        "Installed {} (previously {})",
        installed,
        env!("CARGO_PKG_VERSION")
    );
    info!(
        "Run `claudestine --version` to verify the update. If it doesn't show {}, another \
         installation comes first in your PATH: `which -a claudestine` lists them all.",
        installed
    );
    Ok(())
}

/// Where the install script puts the binary.
fn install_path() -> Result<PathBuf> {
    let home = home_dir().context("Couldn't find the home directory")?;
    Ok(home.join(".local/bin/claudestine"))
}

/// The version the binary at `path` reports, e.g. `1.0.0`.
fn installed_version(path: &Path) -> Result<String> {
    let output = Command::new(path)
        .arg("--version")
        .output()
        .with_context(|| format!("Couldn't run {}", path.display()))?;
    ensure_success("claudestine --version", &output)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .split_whitespace()
        .last()
        .map(str::to_owned)
        .with_context(|| format!("{} didn't report a version", path.display()))
}

/// Downloads completely before returning, so that a failed or partial download is never
/// executed.
fn download(url: &str) -> Result<String> {
    let output = Command::new("curl")
        .args(["-fsSL", url])
        .output()
        .context("Couldn't run curl")?;
    ensure_success("curl", &output)?;
    let content = String::from_utf8(output.stdout)?;
    ensure!(!content.trim().is_empty(), "{} is empty", url);
    Ok(content)
}

/// Runs `script` with bash, since it relies on features `sh` doesn't have everywhere.
fn run_script(script: &str, debug: bool) -> Result<()> {
    let mut command = Command::new("bash");
    command.args(["-c", script]).stdin(Stdio::null());
    if debug {
        command.stdout(Stdio::inherit()).stderr(Stdio::inherit());
    }
    let output = command.output().context("Couldn't run bash")?;
    ensure_success("bash", &output)
}

fn ensure_success(program: &str, output: &Output) -> Result<()> {
    if output.status.success() {
        return Ok(());
    }
    // Empty if the output was already shown.
    let stderr = String::from_utf8_lossy(&output.stderr);
    match stderr.trim() {
        "" => bail!("{} failed with {}", program, output.status),
        stderr => bail!("{} failed with {}:\n{}", program, output.status, stderr),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_and_empty_downloads_are_errors() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("install.sh");
        let url = format!("file://{}", file.display());

        assert!(download(&url).is_err());
        std::fs::write(&file, "\n").unwrap();
        assert!(download(&url).is_err());
        std::fs::write(&file, "echo hi").unwrap();
        assert_eq!(download(&url).unwrap(), "echo hi");
    }

    #[test]
    fn runs_bash_scripts_and_reports_their_errors() {
        run_script("set -euo pipefail\n[[ a == a ]]", false).unwrap();

        let error = run_script("echo 'no release' >&2; exit 3", false).unwrap_err();
        assert!(error.to_string().contains("no release"), "{error}");
    }
}
