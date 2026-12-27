use std::time::{SystemTime, UNIX_EPOCH};

use crate::{
    logger::{BOLD_ORANGE, DIM, ORANGE, paint},
    workspace::Workspace,
};

/// The Claude mascot. All lines have the same width, so that text fits next to it.
const MASCOT: [&str; 3] = [
    " ▐▛███▜▌ ", //
    "▝▜█████▛▘",
    "  ▘▘ ▝▝  ",
];

/// One of these is shown at random. Keep them short enough for a single line.
const QUOTES: &[&str] = &[
    "I'll fix it in prod.",
    "git blame is like a mirror: it usually shows you.",
    "Works on my machine. So we shipped my machine.",
    "It's not a bug, it's an undocumented feature.",
    "There is no cloud, just someone else's computer.",
    "It's always DNS.",
    "Nothing is as permanent as a temporary fix.",
    "// TODO: remove this before the release (2014)",
    "99 bugs in the code, fix one, 127 bugs in the code.",
    "Have you tried turning it off and on again?",
    "Weeks of coding can save you hours of planning.",
    "It compiles, ship it.",
    "Friday, 16:59. Perfect time to deploy.",
    "My code has no bugs, only surprises.",
    "The S in IoT stands for security.",
    "I don't always test, but when I do, it's in prod.",
    "git commit -m \"final fix 2, really this time\"",
    "Two hard things: caching, naming and off-by-one errors.",
    "chmod 777 and pray.",
    "No one can hack you if nothing works.",
];

/// The mascot with the version, the workspace and a random quote next to it.
pub fn welcome_message(workspace: &Workspace) -> String {
    let version = format!(
        "v{} · {}",
        env!("CARGO_PKG_VERSION"),
        workspace.config.workspace_identifier
    );
    let text = [
        format!("Welcome to {}!", paint(BOLD_ORANGE, "claudestine")),
        paint(DIM, &version),
        paint(DIM, random_quote()),
    ];
    let lines: Vec<String> = MASCOT
        .iter()
        .zip(text)
        .map(|(mascot, text)| format!("{}  {}", paint(ORANGE, mascot), text))
        .collect();
    // Starts on its own line, since messages have a prefix with `--debug`.
    format!("\n{}\n", lines.join("\n"))
}

fn random_quote() -> &'static str {
    // The clock is random enough for this and saves a dependency.
    let micros = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_micros() as usize);
    QUOTES[micros % QUOTES.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_aligned_next_to_the_mascot() {
        let widths = MASCOT.map(|line| line.chars().count());
        assert_eq!(widths, [widths[0]; 3]);
    }

    #[test]
    fn quotes_fit_next_to_the_mascot_in_a_narrow_terminal() {
        for quote in QUOTES {
            assert!(quote.chars().count() <= 60, "{quote}");
        }
    }
}
