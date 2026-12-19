use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use parking_lot::Mutex;

#[derive(Clone, Debug, Default)]
pub struct Diagnostics {
    file: Option<Arc<Mutex<File>>>,
}

impl Diagnostics {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("create log directory {}", parent.display()))?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .with_context(|| format!("open diagnostics log {}", path.display()))?;
        Ok(Self {
            file: Some(Arc::new(Mutex::new(file))),
        })
    }

    pub fn log(&self, message: impl AsRef<str>) {
        let Some(file) = &self.file else {
            return;
        };
        let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let mut file = file.lock();
        let _ = writeln!(
            file,
            "{}.{:03} {}",
            elapsed.as_secs(),
            elapsed.subsec_millis(),
            message.as_ref()
        );
    }
}
