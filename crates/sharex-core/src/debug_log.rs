//! The debug log (`DebugHelper`, `Logger`): every log line of this run, kept in memory for the Debug log window
//! and appended to `Logs/ShareX-Log-yyyy-MM.txt` in the personal folder.

use chrono::{DateTime, Local};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Called with each new line, under the log's lock: it must not log.
pub type Listener = Box<dyn Fn(&str) + Send>;

/// The text of the log, its file and the windows that show it.
#[derive(Default)]
pub struct DebugLog {
    text: String,
    file: Option<(PathBuf, File)>,
    listeners: Vec<(u64, Listener)>,
    next_id: u64,
}

impl DebugLog {
    pub const fn new() -> Self {
        Self { text: String::new(), file: None, listeners: Vec::new(), next_id: 0 }
    }

    /// `Logger.WriteLine`: `message` with the time in front (`Logger.MessageFormat`) and a line break.
    pub fn write_line(&mut self, time: DateTime<Local>, message: &str) {
        let line = format_line(time, message);
        self.text.push_str(&line);
        if let Some((path, file)) = &mut self.file
            && let Err(e) = file.write_all(line.as_bytes())
        {
            // Not `log::`: this runs inside the logger.
            eprintln!("cannot write the log file {}: {e}", path.display());
        }
        for (_, listener) in &self.listeners {
            listener(&line);
        }
    }

    /// Starts appending to `path`, with the lines written so far first, so the file holds the whole run.
    pub fn set_file(&mut self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(self.text.as_bytes())?;
        self.file = Some((path.to_path_buf(), file));
        Ok(())
    }

    /// `Logger.LogFilePath`.
    pub fn file_path(&self) -> Option<&Path> {
        self.file.as_ref().map(|(path, _)| path.as_path())
    }

    /// `Logger.ToString`.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// `Logger.MessageAdded`: `listener` gets every line written after this call. Returns the text so far, taken
    /// together with the subscription so no line is missed or shown twice, and the id for [`Self::unsubscribe`].
    pub fn subscribe(&mut self, listener: Listener) -> (String, u64) {
        let id = self.next_id;
        self.next_id += 1;
        self.listeners.push((id, listener));
        (self.text.clone(), id)
    }

    pub fn unsubscribe(&mut self, id: u64) {
        self.listeners.retain(|(i, _)| *i != id);
    }
}

/// `{0:yyyy-MM-dd HH:mm:ss.fff} - {1}` and a line break.
pub fn format_line(time: DateTime<Local>, message: &str) -> String {
    format!("{} - {message}\n", time.format("%Y-%m-%d %H:%M:%S%.3f"))
}

/// A log record as a debug log message. Information messages are written as they are, like `DebugHelper.WriteLine`;
/// the other levels get the level in front so warnings and errors stand out.
pub fn record_message(record: &log::Record) -> String {
    match record.level() {
        log::Level::Info => record.args().to_string(),
        level => format!("{level}: {}", record.args()),
    }
}

/// `ShareX-Log-yyyy-MM.txt` (`AppPaths.LogsFilePath`).
pub fn file_name(time: DateTime<Local>) -> String {
    format!("ShareX-Log-{}.txt", time.format("%Y-%m"))
}

static LOG: Mutex<DebugLog> = Mutex::new(DebugLog::new());

/// The application's debug log (`DebugHelper.Logger`).
pub fn get() -> MutexGuard<'static, DebugLog> {
    LOG.lock().unwrap_or_else(|e| e.into_inner())
}

/// `DebugHelper.WriteLine`.
pub fn write_line(message: &str) {
    get().write_line(Local::now(), message);
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::sync::Arc;

    fn time() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 11, 23, 9, 5, 7).unwrap() + chrono::Duration::milliseconds(42)
    }

    #[test]
    fn lines_have_the_time_in_front() {
        assert_eq!(format_line(time(), "Hello"), "2026-11-23 09:05:07.042 - Hello\n");
        assert_eq!(file_name(time()), "ShareX-Log-2026-11.txt");
    }

    #[test]
    fn records_show_the_level_unless_information() {
        let info = log::Record::builder().level(log::Level::Info).args(format_args!("started")).build();
        let error = log::Record::builder().level(log::Level::Error).args(format_args!("failed")).build();
        assert_eq!(record_message(&info), "started");
        assert_eq!(record_message(&error), "ERROR: failed");
    }

    #[test]
    fn subscribers_get_only_the_lines_after_the_text_they_were_given() {
        let mut log = DebugLog::new();
        log.write_line(time(), "one");
        let seen = Arc::new(Mutex::new(String::new()));
        let sink = seen.clone();
        let (text, id) = log.subscribe(Box::new(move |line| sink.lock().unwrap().push_str(line)));
        log.write_line(time(), "two");
        log.unsubscribe(id);
        log.write_line(time(), "three");
        assert_eq!(text, format_line(time(), "one"));
        assert_eq!(*seen.lock().unwrap(), format_line(time(), "two"));
        assert_eq!(log.text().lines().count(), 3);
    }

    #[test]
    fn the_file_gets_the_earlier_lines_and_the_new_ones() {
        let dir = std::env::temp_dir().join(format!("sharex-debug-log-{}", std::process::id()));
        let path = dir.join("Logs").join("ShareX-Log-test.txt");
        let _ = std::fs::remove_dir_all(&dir);
        let mut log = DebugLog::new();
        log.write_line(time(), "before");
        assert_eq!(log.file_path(), None);
        log.set_file(&path).unwrap();
        log.write_line(time(), "after");
        assert_eq!(log.file_path(), Some(path.as_path()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), log.text());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
