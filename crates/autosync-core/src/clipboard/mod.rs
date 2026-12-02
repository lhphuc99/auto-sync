//! Clipboard access and sync logic.
pub mod logic;
#[cfg(feature = "desktop-clipboard")]
pub mod desktop;
pub mod net;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use anyhow::{bail, Result};

use crate::types::ClipContent;

/// OS clipboard. Desktop: arboard; Android: Tauri plugin; tests: [`MemoryClipboard`].
pub trait ClipboardBackend: Send + Sync {
    fn read(&self) -> Result<Option<ClipContent>>;
    fn write(&self, c: &ClipContent) -> Result<()>;
}

/// In-memory clipboard for tests (and as a no-op fallback).
#[derive(Default)]
pub struct MemoryClipboard {
    content: Mutex<Option<ClipContent>>,
    failing: AtomicBool,
}

impl MemoryClipboard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes every read/write fail (simulates a broken clipboard).
    pub fn set_failing(&self, f: bool) {
        self.failing.store(f, Ordering::SeqCst);
    }
}

impl ClipboardBackend for MemoryClipboard {
    fn read(&self) -> Result<Option<ClipContent>> {
        if self.failing.load(Ordering::SeqCst) {
            bail!("clipboard unavailable");
        }
        Ok(self.content.lock().unwrap().clone())
    }

    fn write(&self, c: &ClipContent) -> Result<()> {
        if self.failing.load(Ordering::SeqCst) {
            bail!("clipboard unavailable");
        }
        *self.content.lock().unwrap() = Some(c.clone());
        Ok(())
    }
}
