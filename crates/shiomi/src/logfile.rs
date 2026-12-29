//! One small log file for finding faults. Names of games never go in here.
use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
    sync::Mutex,
    time::Instant,
};

struct Log {
    file: Mutex<Option<File>>,
    start: Instant,
    loud: bool,
}

impl log::Log for Log {
    fn enabled(&self, about: &log::Metadata) -> bool {
        about.level() <= if about.target().starts_with("shiomi") { log::Level::Debug } else { log::Level::Warn }
    }
    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let seconds = self.start.elapsed().as_secs_f32();
        let line = format!("{seconds:9.3} {:5} {}: {}\n", record.level(), record.target(), record.args());
        if self.loud {
            eprint!("{line}");
        }
        if let Some(file) = self.file.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = file.write_all(line.as_bytes());
        }
    }
    fn flush(&self) {}
}

/// Starts the log. The one before is kept as `shiomi.log.old`. `SHIOMI_LOG=1` also prints it.
pub fn start(path: &Path) {
    let _ = std::fs::rename(path, path.with_extension("log.old"));
    let file = OpenOptions::new().create(true).append(true).open(path).ok();
    let log = Log { file: Mutex::new(file), start: Instant::now(), loud: std::env::var_os("SHIOMI_LOG").is_some() };
    if log::set_boxed_logger(Box::new(log)).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }
}
