pub mod account_mail;
pub mod activities;
pub mod admin;
pub mod ai;
pub mod ai_reports;
pub mod api_tokens;
pub mod approvals;
pub mod archive;
pub mod assets;
pub mod auth;
pub mod backups;
pub mod board_import;
pub mod card_files;
pub mod card_types;
pub mod cards;
pub mod checklists;
pub mod components;
pub mod dashboards;
pub mod docs;
pub mod extension_credentials;
pub mod extension_listing;
pub mod extension_pages;
pub mod extension_runtime;
pub mod extension_service;
pub mod extensions;
pub mod files;
pub mod forms;
pub mod goals;
pub mod home;
pub mod imports;
pub mod links;
pub mod lists;
pub mod logos;
pub mod mcp;
pub mod mcp_services;
pub mod mcp_wiki;
pub mod metrics;
pub mod mfa;
pub mod notifications;
pub mod ops;
pub mod ops_alerts;
pub mod ops_intake;
pub mod passkeys;
pub mod projects;
pub mod query;
pub mod releases;
pub mod service_desk;
pub mod sessions;
pub mod shortcuts;
pub mod spaces;
pub mod sprints;
pub mod time_tracking;
pub mod users;
pub mod version;
pub mod wiki;
pub mod wiki_extras;
pub mod wiki_properties;
pub mod wiki_share;
pub mod wiki_social;
pub mod wiki_templates;
pub mod workspaces;

use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct OkOut {
    pub ok: bool,
}
