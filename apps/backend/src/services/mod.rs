//! Infrastructure and background work: mail, file storage, realtime fan-out, notifications, the
//! scheduler, live collaboration, third-party integrations and the one-off upstream import.

pub mod ai;
pub mod ai_automation;
pub mod ai_templates;
pub mod assets;
pub mod backup;
pub mod collab;
pub mod diagram;
pub mod events;
pub mod extensions;
pub mod history;
pub mod hub;
pub mod import;
pub mod integrations;
pub mod intel;
pub mod mailer;
pub mod migrate;
pub mod notify;
pub mod ops;
pub mod scheduler;
pub mod service_desk;
pub mod storage;
pub mod version;
