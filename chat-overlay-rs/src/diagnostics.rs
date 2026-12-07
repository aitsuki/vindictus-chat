use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

static LOG_LOCK: Mutex<()> = Mutex::new(());
const MAX_LOG_BYTES: u64 = 1024 * 1024;

pub fn directory() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("Noban").join("ChatOverlay"))
}

pub fn log(event: impl std::fmt::Display) {
    let Some(dir) = directory().map(|p| p.join("logs")) else {
        return;
    };
    let Ok(_guard) = LOG_LOCK.lock() else { return };
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let current = dir.join("overlay.log");
    let older = dir.join("overlay.1.log");
    let oldest = dir.join("overlay.2.log");
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let line = format!(
        "{}.{:03} {event}\n",
        timestamp.as_secs(),
        timestamp.subsec_millis()
    );
    if line.len() as u64 > MAX_LOG_BYTES {
        return;
    }
    if fs::metadata(&current).is_ok_and(|file| file.len() + line.len() as u64 > MAX_LOG_BYTES) {
        let _ = fs::remove_file(&oldest);
        let _ = fs::rename(&older, &oldest);
        if fs::rename(&current, &older).is_err() {
            return;
        }
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(current) {
        let _ = file.write_all(line.as_bytes());
    }
}
