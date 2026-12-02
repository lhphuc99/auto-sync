//! AutoSync core: discovery, pairing, clipboard sync and file transfer.
//! Platform-independent; the Tauri shell only talks to [`node::Node`].

pub mod addresses;
pub mod client;
pub mod clipboard;
pub mod discovery;
pub mod events;
pub mod identity;
pub mod node;
pub mod pairing;
pub mod peers;
pub mod server;
pub mod store;
pub mod tls;
pub mod transfer;
pub mod types;

pub use events::Event;
pub use types::*;
