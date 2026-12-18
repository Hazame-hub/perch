//! Protocole v1 partagé avec l'extension (src/core/notch.ts) :
//!   GET  /wlp/v1/ping     → {"app":"notch","version":1,"name":…}
//!   GET  /wlp/v1/entries  → {"entries":[{"id","start","end","text"}]}   (start/end en ms epoch)
//!   GET  /wlp/v1/entries?wait=25 → idem, mais attend (≤ 30 s) qu'il y ait au moins une réponse (si ping.features ∋ "wait")
//!   POST /wlp/v1/ack      ← {"ids":[…]} → {"removed":n}
//!   POST /wlp/v1/plan     ← {"days":[{"date":"YYYY-MM-DD","tasks":[{"key","summary","sec"?,"note"?,"done"?}]}],
//!                             "meetings"?:[{"start","end","title","join"?}],
//!                             "tickets"?:[{"key","summary","status"?,"rem"?,"over"?}]} → {"days":n,"meetings":m|null,"tickets":t|null}
//!   POST /wlp/v1/progress ← {"items":[{"id","name","received","total","state"}]} → {"items":n}   (téléchargements)
//! Chaque requête doit porter « X-WLP: 1 » et une Origin chrome-extension://… ou moz-extension://… (ou l'id exact si configuré).
pub mod call;
pub mod coder;
pub mod commands;
pub mod comps;
pub mod config;
pub mod focus;
pub mod gitlab;
pub mod ide;
pub mod ipcalc;
pub mod journal;
pub mod notify;
pub mod ics;
pub mod pam;
pub mod launcher;
pub mod notes;
pub mod palette;
pub mod plan;
pub mod pomodoro;
pub mod position;
pub mod progress;
pub mod queue;
pub mod rec;
pub mod reminder;
pub mod schedule;
pub mod shelf;
pub mod tools;
pub mod server;
pub mod update;
pub mod web;

pub const PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_PORT: u16 = 47821;
