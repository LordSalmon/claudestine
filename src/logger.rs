use std::{
    io::{IsTerminal, stderr},
    sync::OnceLock,
    time::{Duration, Instant},
};

use log::{Level, LevelFilter, Log, Metadata, Record};

struct Logger {
    debug: bool,
    color: bool,
    start: Instant,
}

// ANSI styles for `paint`.
const RED: &str = "31";
const YELLOW: &str = "33";
pub const DIM: &str = "2";
pub const ORANGE: &str = "38;5;173";
pub const BOLD_ORANGE: &str = "1;38;5;173";

static LOGGER: OnceLock<Logger> = OnceLock::new();

/// Logs to stderr, so that stdout only contains actual results. Prints plain messages by
/// default, `debug` adds debug messages and shows time, level and module for each one.
pub fn init(debug: bool) {
    let logger = LOGGER.get_or_init(|| Logger {
        debug,
        color: stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none(),
        start: Instant::now(),
    });
    if log::set_logger(logger).is_ok() {
        log::set_max_level(if debug {
            LevelFilter::Debug
        } else {
            LevelFilter::Info
        });
    }
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let prefix = if self.debug {
                debug_prefix(self.start.elapsed(), record.level(), record.target())
            } else {
                plain_prefix(record.level()).to_string()
            };
            let prefix = match record.level() {
                Level::Error => paint(RED, &prefix),
                Level::Warn => paint(YELLOW, &prefix),
                _ => prefix,
            };
            eprintln!("{}{}", prefix, record.args());
        }
    }

    fn flush(&self) {}
}

fn plain_prefix(level: Level) -> &'static str {
    match level {
        Level::Error => "Error: ",
        Level::Warn => "Warning: ",
        _ => "",
    }
}

fn debug_prefix(elapsed: Duration, level: Level, target: &str) -> String {
    format!("[{:.3}s {level} {target}] ", elapsed.as_secs_f32())
}

/// Styles `text` for messages. Returns it unchanged if colors aren't supported or wanted.
pub fn paint(style: &str, text: &str) -> String {
    if LOGGER.get().is_some_and(|logger| logger.color) {
        format!("\x1b[{style}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_problems_are_labeled_without_debug() {
        assert_eq!(plain_prefix(Level::Info), "");
        assert_eq!(plain_prefix(Level::Warn), "Warning: ");
        assert_eq!(plain_prefix(Level::Error), "Error: ");
    }

    #[test]
    fn debug_prefix_shows_time_level_and_module() {
        assert_eq!(
            debug_prefix(
                Duration::from_millis(1234),
                Level::Info,
                "claudestine::update"
            ),
            "[1.234s INFO claudestine::update] "
        );
    }
}
