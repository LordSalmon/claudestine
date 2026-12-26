use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeOAuth {
    access_token: String,
    refresh_token: String,
    expires_at: i64,
    scopes: Vec<String>,
    subscription_type: String,
    rate_limit_tier: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeCredentials {
    claude_ai_oauth: ClaudeOAuth,
}

pub fn credentials_record() -> Result<Option<ClaudeCredentials>> {
    let output = Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            "Claude Code-credentials",
            "-w",
        ])
        .output()?;

    if !output.status.success() {
        bail!("Couldn't parse the command output")
    }

    let json = String::from_utf8(output.stdout)?;
    if let Ok(parsed_credentials) = serde_json::from_str::<ClaudeCredentials>(json.trim()) {
        Ok(Some(parsed_credentials))
    } else {
        Ok(None)
    }
}
