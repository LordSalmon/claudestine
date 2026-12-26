use std::process::Command;

use crate::workspace::Workspace;

pub fn has_running_workspace_container(workspace: &Workspace) -> bool {
    let mut command_builder = Command::new("docker");
    command_builder.args(["ps", "--format", "'{{.ID}}|{{.Image}}|{{.Names}}'"]);
    if let Ok(output) = command_builder.output() {
        if let Ok(stdout) = String::from_utf8(output.stdout) {
            stdout
                .split("\n")
                .into_iter()
                .find(|e| e.contains(workspace.identifier().as_str()))
                .is_some()
        } else {
            false
        }
    } else {
        false
    }
}
