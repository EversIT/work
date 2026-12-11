//! Service desk e-mail: the instance's own addresses for desks (`support@<domain>`), received
//! through one catch-all IMAP mailbox, like the address Jira gives every service project.
//! Mailboxes of a customer's own mail server are set per desk in the app instead.

use std::env;

use super::{flag, ConfigError};

#[derive(Clone)]
pub struct ImapConfig {
    pub host: String,
    pub port: u16,
    /// Implicit TLS (port 993). `false` only for a local test server.
    pub tls: bool,
    pub user: String,
    pub pass: String,
    pub folder: String,
}

#[derive(Clone)]
pub struct ServiceDeskMailConfig {
    /// Desks get `<local>@<domain>`.
    pub domain: String,
    /// With one mailbox instead of a catch-all domain: desks get `<user>+<local>@<domain>`.
    pub plus_user: Option<String>,
    /// The mailbox all of these addresses are delivered to.
    pub imap: ImapConfig,
}

impl ServiceDeskMailConfig {
    /// The address of the desk with this local part.
    pub fn address(&self, local: &str) -> String {
        match &self.plus_user {
            Some(user) => format!("{user}+{local}@{}", self.domain),
            None => format!("{local}@{}", self.domain),
        }
    }

    /// The desk local part an address belongs to, if it is one of ours.
    pub fn local_of(&self, address: &str) -> Option<String> {
        let address = address.trim().to_ascii_lowercase();
        let (local, domain) = address.rsplit_once('@')?;
        if domain != self.domain {
            return None;
        }
        let local = match &self.plus_user {
            Some(user) => local.strip_prefix(user.as_str())?.strip_prefix('+')?,
            // A catch-all domain also takes `support+anything@`, as most mail servers do.
            None => local.split('+').next()?,
        };
        (!local.is_empty()).then(|| local.to_owned())
    }
}

pub(super) fn service_desk_from_env() -> Result<Option<ServiceDeskMailConfig>, ConfigError> {
    let domain = match env::var("WORK_SERVICEDESK_MAIL_DOMAIN") {
        Ok(d) if !d.trim().is_empty() => d.trim().to_ascii_lowercase(),
        _ => return Ok(None),
    };
    let var = |name: &'static str| -> Result<String, ConfigError> {
        match env::var(name) {
            Ok(v) if !v.trim().is_empty() => Ok(v.trim().to_owned()),
            _ => Err(ConfigError::Invalid(format!(
                "WORK_SERVICEDESK_MAIL_DOMAIN needs {name} (the mailbox its mail is delivered to)"
            ))),
        }
    };
    let port = match env::var("WORK_SERVICEDESK_IMAP_PORT") {
        Ok(p) if !p.trim().is_empty() => p.trim().parse().map_err(|_| {
            ConfigError::Invalid("WORK_SERVICEDESK_IMAP_PORT must be a port number".into())
        })?,
        _ => 993,
    };
    let plus_user = env::var("WORK_SERVICEDESK_MAIL_USER")
        .ok()
        .map(|u| u.trim().to_ascii_lowercase())
        .filter(|u| !u.is_empty());
    Ok(Some(ServiceDeskMailConfig {
        domain,
        plus_user,
        imap: ImapConfig {
            host: var("WORK_SERVICEDESK_IMAP_HOST")?,
            port,
            tls: !flag("WORK_SERVICEDESK_IMAP_INSECURE"),
            user: var("WORK_SERVICEDESK_IMAP_USER")?,
            pass: var("WORK_SERVICEDESK_IMAP_PASS")?,
            folder: env::var("WORK_SERVICEDESK_IMAP_FOLDER")
                .ok()
                .filter(|f| !f.trim().is_empty())
                .unwrap_or_else(|| "INBOX".into()),
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(plus: Option<&str>) -> ServiceDeskMailConfig {
        ServiceDeskMailConfig {
            domain: "help.example.com".into(),
            plus_user: plus.map(str::to_owned),
            imap: ImapConfig {
                host: "imap.example.com".into(),
                port: 993,
                tls: true,
                user: "u".into(),
                pass: "p".into(),
                folder: "INBOX".into(),
            },
        }
    }

    #[test]
    fn addresses_map_to_desks_and_back() {
        let c = cfg(None);
        assert_eq!(c.address("it"), "it@help.example.com");
        assert_eq!(c.local_of("IT@Help.Example.com").as_deref(), Some("it"));
        assert_eq!(c.local_of("it+x@help.example.com").as_deref(), Some("it"));
        assert_eq!(c.local_of("it@example.com"), None);
        let c = cfg(Some("desk"));
        assert_eq!(c.address("it"), "desk+it@help.example.com");
        assert_eq!(
            c.local_of("desk+it@help.example.com").as_deref(),
            Some("it")
        );
        assert_eq!(c.local_of("desk@help.example.com"), None);
        assert_eq!(c.local_of("other+it@help.example.com"), None);
    }
}
