use std::{
    fs,
    path::{Path, PathBuf},
};

use glob::{Pattern, glob};
use log::debug;

pub struct IgnoreRule {
    /// The rule as written, without comments and leading slash.
    pub pattern: String,
    pub files: Vec<PathBuf>,
    pub exclude: bool,
}

pub struct IgnoreRuleSet {
    /// The ignore file the rules come from.
    pub file: PathBuf,
    pub rules: Vec<IgnoreRule>,
}

/// Parses an ignore file. Its rules are relative to `root`, and so are the resulting paths.
pub fn parse_ignore_rule_set(root: &Path, ignore_file_path: PathBuf) -> IgnoreRuleSet {
    debug!("Capturing ignore rules from {}", ignore_file_path.display());
    let content = fs::read_to_string(&ignore_file_path).unwrap();
    return IgnoreRuleSet {
        file: ignore_file_path,
        rules: sanitize_ignore_file(content)
            .iter()
            .map(|l| IgnoreRule {
                pattern: l.clone(),
                files: parse_ignore_rule(root, l),
                exclude: l.starts_with("!"),
            })
            .collect(),
    };
}

fn sanitize_ignore_file(content: String) -> Vec<String> {
    let lines = Vec::from_iter(
        content
            .split("\n")
            .map(|l| strip_comment(l).trim())
            .filter(|l| l.len() > 0)
            .map(|l| l.to_string())
            .map(|l| {
                if let Some(stripped) = l.strip_prefix("/") {
                    stripped.to_string()
                } else {
                    l
                }
            })
            .map(|l| {
                if l.starts_with("!/") {
                    format!("!{}", l.strip_prefix("!/").unwrap()).to_string()
                } else {
                    l
                }
            })
            .into_iter(),
    );
    return lines;
}

/// Cuts off a comment. `#` only starts one at the beginning of the line or after
/// whitespace, elsewhere it is part of the name.
fn strip_comment(line: &str) -> &str {
    let comment = line
        .char_indices()
        .find(|&(i, c)| c == '#' && (i == 0 || line[..i].ends_with(char::is_whitespace)));
    comment.map_or(line, |(i, _)| &line[..i])
}

fn parse_ignore_rule(root: &Path, line: &str) -> Vec<PathBuf> {
    // Only a leading `!` marks an exception, elsewhere it is part of the name.
    let line = line.strip_prefix('!').unwrap_or(line);
    let mut paths = Vec::new();
    if line.contains("*") {
        let pattern = format!("{}/{}", Pattern::escape(&root.to_string_lossy()), line);
        for path in glob(&pattern).expect("Couldn't read file") {
            match path {
                Ok(p) => paths.push(p.strip_prefix(root).unwrap_or(&p).to_path_buf()),
                Err(_) => paths.push(PathBuf::from(line)),
            };
        }
    } else {
        paths.push(PathBuf::from(line))
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses `rules` in a workspace containing `files` and returns each rule as
    /// (exclude, sorted relative paths).
    fn parse(files: &[&str], rules: &str) -> Vec<(bool, Vec<String>)> {
        let root = tempfile::tempdir().unwrap();
        for file in files {
            let path = root.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        let ignore_file = root.path().join("isolates");
        fs::write(&ignore_file, rules).unwrap();
        parse_ignore_rule_set(root.path(), ignore_file)
            .rules
            .into_iter()
            .map(|rule| {
                let mut files: Vec<_> = rule
                    .files
                    .iter()
                    .map(|file| file.display().to_string())
                    .collect();
                files.sort();
                (rule.exclude, files)
            })
            .collect()
    }

    fn rule(exclude: bool, files: &[&str]) -> (bool, Vec<String>) {
        (exclude, files.iter().map(|f| f.to_string()).collect())
    }

    #[test]
    fn skips_comments_and_blank_lines() {
        assert_eq!(
            parse(&[], "# comment\n\n  \n.env # trailing\n"),
            [rule(false, &[".env"])]
        );
    }

    #[test]
    fn keeps_hashes_inside_names() {
        assert_eq!(
            parse(&[], "foo#bar.key\n.env#note\na#b # note\n"),
            [
                rule(false, &["foo#bar.key"]),
                rule(false, &[".env#note"]),
                rule(false, &["a#b"])
            ]
        );
    }

    #[test]
    fn strips_leading_slashes() {
        assert_eq!(
            parse(&[], "/secrets\n!/secrets/public\n"),
            [rule(false, &["secrets"]), rule(true, &["secrets/public"])]
        );
    }

    #[test]
    fn expands_globs_relative_to_the_root() {
        let files = ["a.env", "b.env", "c.txt", "nested/d.env"];
        assert_eq!(
            parse(&files, "*.env\n**/d.env\n"),
            [
                rule(false, &["a.env", "b.env"]),
                rule(false, &["nested/d.env"])
            ]
        );
    }

    #[test]
    fn expands_globs_in_exceptions() {
        assert_eq!(
            parse(&["config/a.env", "config/b.env"], "!config/*.env\n"),
            [rule(true, &["config/a.env", "config/b.env"])]
        );
    }

    #[test]
    fn keeps_exclamation_marks_inside_names() {
        assert_eq!(parse(&[], "wow!.key\n"), [rule(false, &["wow!.key"])]);
    }
}
