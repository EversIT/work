//! End-to-end tests. They run against a real Postgres (`DATABASE_URL`), and some also against
//! Mailpit, S3Mock and Azurite; see docs/DEVELOPMENT.md.

mod accounts;
mod admin;
mod ai;
mod collab;
mod domain;
mod harness;
mod home;
mod hooks;
mod imports;
mod links;
mod mcp_wiki;
mod migrate;
mod passkeys;
mod realtime;
mod security;
mod sso;
mod storage;
mod version;
mod wiki;
mod wiki_extras;
