//! Protocole v1 partagé avec l'extension (src/core/notch.ts) :
//!   GET  /wlp/v1/ping     → {"app":"notch","version":1,"name":…}
//!   GET  /wlp/v1/entries  → {"entries":[{"id","start","end","text"}]}   (start/end en ms epoch)
//!   POST /wlp/v1/ack      ← {"ids":[…]} → {"removed":n}
//!   POST /wlp/v1/plan     ← {"days":[{"date":"YYYY-MM-DD","tasks":[{"key","summary","sec"?,"note"?,"done"?}]}],
//!                             "meetings"?:[{"start","end","title","join"?}]} → {"days":n,"meetings":m|null}
//! Chaque requête doit porter « X-WLP: 1 » et une Origin chrome-extension://… (ou l'id exact si configuré).
pub mod config;
pub mod focus;
pub mod notes;
pub mod plan;
pub mod queue;
pub mod schedule;
pub mod server;

pub const PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_PORT: u16 = 47821;
