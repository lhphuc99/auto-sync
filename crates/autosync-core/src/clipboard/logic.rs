//! Clipboard sync state machine, free of I/O so it can be tested directly.
//!
//! - Loop guard: the hash of what we last saw/wrote; an unchanged clipboard or
//!   the value we just wrote for a peer is never sent again.
//! - Every item id seen (sent or received) is remembered; duplicates dropped.
//! - Offline peers keep only the newest item.
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::types::{ClipContent, ClipItem, DeviceId};

/// Clipboard errors are shown once they last this long (Req 4.8).
pub const ERROR_REPORT_AFTER: Duration = Duration::from_secs(30);
const SEEN_IDS_CAP: usize = 1024;

#[derive(Debug)]
pub enum LocalChange {
    Send(ClipItem),
    TooLarge { bytes: u64 },
    Ignore,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RemoteAction {
    /// Write it to the clipboard (and history).
    Apply,
    Duplicate,
    /// Sync is off: do nothing.
    Disabled,
}

pub struct ClipSync {
    me: DeviceId,
    last_seen: Option<String>,
    written: Option<String>,
    seen_ids: HashSet<Uuid>,
    seen_order: VecDeque<Uuid>,
    pending: HashMap<DeviceId, ClipItem>,
    error_since: Option<Instant>,
    error_reported: bool,
}

impl ClipSync {
    pub fn new(me: DeviceId) -> Self {
        ClipSync {
            me,
            last_seen: None,
            written: None,
            seen_ids: HashSet::new(),
            seen_order: VecDeque::new(),
            pending: HashMap::new(),
            error_since: None,
            error_reported: false,
        }
    }

    /// Result of polling the local clipboard.
    pub fn on_local_read(&mut self, c: Option<ClipContent>, enabled: bool, max_bytes: u64) -> LocalChange {
        let Some(c) = c else { return LocalChange::Ignore };
        let hash = c.hash();
        if self.last_seen.as_deref() == Some(hash.as_str()) {
            return LocalChange::Ignore;
        }
        self.last_seen = Some(hash.clone());
        if self.written.as_deref() == Some(hash.as_str()) || !enabled {
            return LocalChange::Ignore;
        }
        self.make_item(c, max_bytes)
    }

    /// "Send clipboard" button / tile: always sends (if not too large).
    pub fn on_manual(&mut self, c: ClipContent, max_bytes: u64) -> LocalChange {
        self.last_seen = Some(c.hash());
        self.make_item(c, max_bytes)
    }

    fn make_item(&mut self, c: ClipContent, max_bytes: u64) -> LocalChange {
        let bytes = c.byte_len();
        if bytes > max_bytes {
            return LocalChange::TooLarge { bytes };
        }
        self.written = None;
        let item = ClipItem::new(self.me.clone(), c);
        self.remember(item.id);
        LocalChange::Send(item)
    }

    /// An item arrived from a peer.
    pub fn on_remote(&mut self, item: &ClipItem, enabled: bool) -> RemoteAction {
        if self.seen_ids.contains(&item.id) {
            return RemoteAction::Duplicate;
        }
        self.remember(item.id);
        if !enabled {
            return RemoteAction::Disabled;
        }
        self.written = Some(item.hash.clone());
        self.last_seen = Some(item.hash.clone());
        RemoteAction::Apply
    }

    /// Keeps `item` for an offline peer, replacing anything older.
    pub fn queue_for(&mut self, peer: &str, item: ClipItem) {
        self.pending.insert(peer.to_string(), item);
    }

    pub fn take_pending(&mut self, peer: &str) -> Option<ClipItem> {
        self.pending.remove(peer)
    }

    /// Returns true exactly once per error streak, after [`ERROR_REPORT_AFTER`].
    pub fn on_backend_error(&mut self, now: Instant) -> bool {
        let since = *self.error_since.get_or_insert(now);
        if !self.error_reported && now.duration_since(since) >= ERROR_REPORT_AFTER {
            self.error_reported = true;
            return true;
        }
        false
    }

    pub fn on_backend_ok(&mut self) {
        self.error_since = None;
        self.error_reported = false;
    }

    fn remember(&mut self, id: Uuid) {
        if self.seen_ids.insert(id) {
            self.seen_order.push_back(id);
            if self.seen_order.len() > SEEN_IDS_CAP {
                if let Some(old) = self.seen_order.pop_front() {
                    self.seen_ids.remove(&old);
                }
            }
        }
    }
}
