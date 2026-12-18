//! End-to-end tests. They run against a real Postgres (`DATABASE_URL`), and some also against
//! Mailpit, S3Mock and Azurite; see docs/DEVELOPMENT.md.

mod accounts;
mod admin;
mod ai;
mod assets;
mod backups;
mod collab;
mod domain;
mod extensions;
mod harness;
mod home;
mod hooks;
mod imports;
mod links;
mod logos;
mod mcp_wiki;
mod migrate;
mod ops;
mod passkeys;
mod query;
mod realtime;
mod releases;
mod security;
mod service_desk;
mod sso;
mod storage;
mod version;
mod wiki;
mod wiki_extras;
