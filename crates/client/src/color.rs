//! Colors for parts of a log line. The logger removes them if the output isn't a terminal.

use std::fmt::Display;

/// Names: of shortcuts, configs and PCs.
pub fn green(text: impl Display) -> String {
    format!("\x1b[1;32m{text}\x1b[22;39m")
}

/// Values: urls, files, ids.
pub fn yellow(text: impl Display) -> String {
    format!("\x1b[33m{text}\x1b[39m")
}

pub fn gray(text: impl Display) -> String {
    format!("\x1b[38;5;7m{text}\x1b[39m")
}
