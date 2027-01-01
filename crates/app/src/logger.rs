use std::fmt::{self, Write};
use std::sync::atomic::{AtomicU8, Ordering};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::registry::LookupSpan;

use script::LogLevel;

/// `[12:00:01.123] F9=k3f-t=msi: text`. The id of the shortcut has the color of the level.
struct Format;

struct Message<'a>(&'a mut String);

impl Visit for Message<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        }
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>, N: for<'a> FormatFields<'a> + 'static> FormatEvent<S, N> for Format {
    fn format_event(&self, _: &FmtContext<'_, S, N>, mut out: Writer<'_>, event: &Event<'_>) -> fmt::Result {
        let mut text = String::new();
        event.record(&mut Message(&mut text));
        let (id_style, style, name) = match *event.metadata().level() {
            Level::ERROR => ("1;91", "31", "ERROR"),
            Level::WARN => ("1;33", "33", "WARN"),
            Level::INFO => ("1;34", "36", "INFO"),
            Level::DEBUG => ("38;5;2", "38;5;7", "DEBUG"),
            Level::TRACE => ("1;35", "38;5;7", "VERBOSE"),
        };
        let time = chrono::Local::now().format("%H:%M:%S%.3f");
        let request = client::request_id();
        let id = request.as_deref().unwrap_or(name);
        if out.has_ansi_escapes() {
            let text = with_line_color(&text, style);
            writeln!(out, "\x1b[38;5;100m[{time}]\x1b[0m \x1b[{id_style}m{id}\x1b[0m: \x1b[{style}m{text}\x1b[0m")
        } else {
            writeln!(out, "[{time}] {id}: {}", without_colors(&text))
        }
    }
}

/// A colored part ends with the default color, this goes back to the color of the line.
fn with_line_color(text: &str, style: &str) -> String {
    text.replace("\x1b[39m", &format!("\x1b[{style}m")).replace("\x1b[22;39m", &format!("\x1b[22;{style}m"))
}

fn without_colors(text: &str) -> String {
    let mut parts = text.split('\x1b');
    let mut result = parts.next().unwrap_or_default().to_owned();
    parts.for_each(|p| result.push_str(p.split_once('m').map_or(p, |(_, rest)| rest)));
    result
}

static LEVEL: AtomicU8 = AtomicU8::new(LogLevel::Log as u8);

pub fn set_level(level: LogLevel) {
    LEVEL.store(level as u8, Ordering::Relaxed);
}

fn is_shown(level: Level) -> bool {
    let needed = match level {
        Level::ERROR => LogLevel::Fatal,
        Level::WARN => LogLevel::Warn,
        Level::INFO => LogLevel::Log,
        Level::DEBUG => LogLevel::Debug,
        Level::TRACE => LogLevel::Verbose,
    };
    needed as u8 <= LEVEL.load(Ordering::Relaxed)
}

pub fn init(level: LogLevel) {
    set_level(level);
    // only our own crates, libraries log a lot. Dynamic, because the config can change the level
    let ours = tracing_subscriber::filter::dynamic_filter_fn(|meta, _| {
        let target = meta.target().split("::").next().unwrap_or_default();
        is_shown(*meta.level()) && ["hotkey_hub", "script", "client", "rgb", "native"].contains(&target)
    });
    use tracing_subscriber::prelude::*;
    let ansi = std::io::IsTerminal::is_terminal(&std::io::stdout());
    let layer = tracing_subscriber::fmt::layer().with_ansi(ansi).event_format(Format).with_filter(ours);
    tracing_subscriber::registry().with(layer).init();
}

#[cfg(test)]
mod tests {
    use client::color::{green, yellow};

    use super::*;

    #[test]
    fn colored_parts_return_to_the_color_of_the_line() {
        let text = format!("POST:204 {} {} void", green("msi"), yellow("/mouse/click"));
        assert_eq!(with_line_color(&text, "36"), "POST:204 \x1b[1;32mmsi\x1b[22;36m \x1b[33m/mouse/click\x1b[36m void");
        assert_eq!(without_colors(&text), "POST:204 msi /mouse/click void");
    }
}
