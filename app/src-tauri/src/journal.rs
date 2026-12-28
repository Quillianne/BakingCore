//! Keeps the latest log lines, to show them in the app.

use std::{
    collections::VecDeque,
    fmt::{self, Write},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tokio::sync::watch;
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{
    EnvFilter, Layer, layer::Context, layer::SubscriberExt, util::SubscriberInitExt,
};

const KEPT: usize = 1000;
/// Details of the app itself are shown, and only the trouble of the libraries.
const FILTER: &str = "warn,BakingCore=info,bakingcore=info,bakingcore_host=info";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Grows with each entry.
    pub number: u64,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    pub level: EntryLevel,
    /// The plugin concerned, if any.
    pub plugin: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum EntryLevel {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Default)]
pub struct Journal {
    entries: Arc<Mutex<VecDeque<Entry>>>,
    /// Number of the last entry.
    last: watch::Sender<u64>,
}

impl Journal {
    /// Receives everything the app logs from now on.
    pub fn start() -> Self {
        let journal = Self::default();
        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| FILTER.into());
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer())
            .with(journal.clone())
            .init();
        journal
    }

    /// The entries that come after a number.
    pub fn after(&self, number: u64) -> Vec<Entry> {
        let entries = self.lock();
        let start = entries.partition_point(|entry| entry.number <= number);
        entries.range(start..).cloned().collect()
    }

    pub fn changes(&self) -> watch::Receiver<u64> {
        self.last.subscribe()
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, level: EntryLevel, line: Line) {
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let mut entries = self.lock();
        let number = entries.back().map_or(1, |entry| entry.number + 1);
        if entries.len() == KEPT {
            entries.pop_front();
        }
        entries.push_back(Entry {
            number,
            at,
            level,
            plugin: line.plugin,
            text: line.message + &line.details,
        });
        self.last.send_replace(number);
    }
}

impl<S: Subscriber> Layer<S> for Journal {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let level = match *event.metadata().level() {
            Level::ERROR => EntryLevel::Error,
            Level::WARN => EntryLevel::Warning,
            _ => EntryLevel::Info,
        };
        let mut line = Line::default();
        event.record(&mut line);
        self.add(level, line);
    }
}

#[derive(Default)]
struct Line {
    plugin: Option<String>,
    message: String,
    details: String,
}

impl Visit for Line {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.record_debug(field, &format_args!("{value}"));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            // `origin` is who asked for a command to be sent to the game.
            "plugin" | "origin" => self.plugin = Some(format!("{value:?}")),
            name => {
                let _ = write!(self.details, " · {name}: {value:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_lines_with_their_plugin() {
        let journal = Journal::default();
        let subscriber = tracing_subscriber::registry().with(journal.clone());
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(plugin = %"a.b", failures = 2, "the plugin stopped");
            for _ in 0..KEPT {
                tracing::info!("again");
            }
        });
        assert_eq!(journal.after(0).len(), KEPT);
        let last = journal.after(KEPT as u64);
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].text, "again");

        let journal = Journal::default();
        let subscriber = tracing_subscriber::registry().with(journal.clone());
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(plugin = %"a.b", failures = 2, "the plugin stopped");
        });
        let entry = &journal.after(0)[0];
        assert_eq!(entry.plugin.as_deref(), Some("a.b"));
        assert_eq!(entry.level, EntryLevel::Warning);
        assert_eq!(entry.text, "the plugin stopped · failures: 2");
    }
}
