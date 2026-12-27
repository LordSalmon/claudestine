# Claudestine

Claudestine runs Claude Code in a Docker container that hides sensitive host files, so Claude can only see what the project allows.

- Files matching `.claudestine/isolates` (one path or wildcard per line, relative to the workspace root) are hidden on purpose. If they look missing or empty, don't try to recover them.
- `.claudestine/Dockerfile` defines this environment's tools. If a tool is missing, ask the user to add it there.
- `build_files` in `config.toml` lists files the Dockerfile copies in. Changing one rebuilds the image on the next start.
- `.claudestine/config.toml` holds the settings. The optional, gitignored `config.local.toml` next to it overrides and extends them per user.
- `mount_path` in these two files sets where the workspace is mounted. Your memory and session history are stored per path, so changing it starts with empty ones.
- `custom_mappings` in these two files defines which extra host paths you can see (e.g. screenshots, tmp dirs, other app output) and where they are mounted.
- If the `.claudestine` files can't be found, `include_claudestine_assets` in `config.toml` is probably unset or `false`.

If something about the environment is unclear, check these files before guessing, and ask the user rather than working around a restriction.

## Integration

Example for `CLAUDE.md` / `AGENTS.md`:

```markdown
## Environment

You may be running inside claudestine, a sandboxed Docker container. See @.claudestine/CLAUDESTINE.md for what that means and where to look when something is unclear. Whether that file is reachable depends on the claudestine settings (`include_claudestine_assets` in `.claudestine/config.toml`).
```
