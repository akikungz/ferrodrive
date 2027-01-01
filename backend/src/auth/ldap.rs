use std::time::Duration;

use ldap3::{ldap_escape, LdapConnAsync, LdapConnSettings, Scope, SearchEntry};
use serde::{Deserialize, Serialize};

use crate::auth::{group_matches, ExternalIdentity};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LdapProviderConfig {
    pub url: String,
    #[serde(default)]
    pub start_tls: bool,
    #[serde(default)]
    pub skip_tls_verify: bool,
    #[serde(default)]
    pub bind_dn: String,
    #[serde(default)]
    pub direct_bind_template: String,
    #[serde(default)]
    pub user_base_dn: String,
    #[serde(default = "default_user_filter")]
    pub user_filter: String,
    #[serde(default = "default_attr_username")]
    pub attr_username: String,
    #[serde(default = "default_attr_display_name")]
    pub attr_display_name: String,
    #[serde(default = "default_attr_email")]
    pub attr_email: String,
    #[serde(default = "default_attr_groups")]
    pub attr_groups: String,
    #[serde(default)]
    pub allowed_group: Option<String>,
    #[serde(default)]
    pub admin_group: Option<String>,
}

fn default_user_filter() -> String {
    "(&(objectClass=person)(|(uid={username})(mail={username})(sAMAccountName={username})))"
        .to_string()
}
fn default_attr_username() -> String {
    "uid".to_string()
}
fn default_attr_display_name() -> String {
    "cn".to_string()
}
fn default_attr_email() -> String {
    "mail".to_string()
}
fn default_attr_groups() -> String {
    "memberOf".to_string()
}

/// Escapes special characters in an LDAP DN value (RFC 4514).
pub fn escape_dn_value(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let total_chars = input.chars().count();
    for (i, ch) in input.chars().enumerate() {
        let needs_escape = matches!(ch, ',' | '+' | '"' | '\\' | '<' | '>' | ';' | '=' | '\0')
            || (i == 0 && (ch == ' ' || ch == '#'))
            || (i == total_chars.saturating_sub(1) && ch == ' ');
        if needs_escape {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Builds a safe RFC 4515 LDAP search filter substituting `{username}`.
pub fn build_user_filter(template: &str, username: &str) -> String {
    let escaped = ldap_escape(username);
    template.replace("{username}", escaped.as_ref())
}

fn build_conn_settings(cfg: &LdapProviderConfig) -> LdapConnSettings {
    LdapConnSettings::new()
        .set_conn_timeout(Duration::from_secs(10))
        .set_starttls(cfg.start_tls)
        .set_no_tls_verify(cfg.skip_tls_verify)
}

fn first_attr(entry: &SearchEntry, key: &str) -> Option<String> {
    entry
        .attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .and_then(|(_, vals)| vals.first().cloned())
        .filter(|v| !v.trim().is_empty())
}

fn all_attrs(entry: &SearchEntry, key: &str) -> Vec<String> {
    entry
        .attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, vals)| vals.clone())
        .unwrap_or_default()
}

/// Authenticates a user against LDAP / Active Directory via LDAPS or StartTLS.
pub async fn authenticate_ldap(
    provider_id: &str,
    cfg: &LdapProviderConfig,
    bind_password: Option<&str>,
    username: &str,
    password: &str,
) -> AppResult<ExternalIdentity> {
    let user_trimmed = username.trim();
    if user_trimmed.is_empty() || password.is_empty() {
        return Err(AppError::unauthorized("Invalid username or password"));
    }
    if cfg.url.trim().is_empty() {
        return Err(AppError::internal("LDAP server URL is not configured"));
    }

    let settings = build_conn_settings(cfg);
    let (conn, mut ldap) = LdapConnAsync::with_settings(settings, cfg.url.trim())
        .await
        .map_err(|e| AppError::internal(format!("LDAP connection failed: {e}")))?;
    ldap3::drive!(conn);

    let attrs_to_fetch = vec![
        cfg.attr_username.as_str(),
        cfg.attr_display_name.as_str(),
        cfg.attr_email.as_str(),
        cfg.attr_groups.as_str(),
        "sAMAccountName",
        "uid",
        "cn",
        "mail",
        "memberOf",
    ];

    let entry = if !cfg.direct_bind_template.trim().is_empty() {
        // Direct Bind DN template mode
        let user_dn = cfg
            .direct_bind_template
            .replace("{username}", &escape_dn_value(user_trimmed));
        let bind_res = ldap
            .simple_bind(&user_dn, password)
            .await
            .map_err(|e| AppError::internal(format!("LDAP bind error: {e}")))?;
        if bind_res.rc != 0 {
            let _ = ldap.unbind().await;
            return Err(AppError::unauthorized("Invalid LDAP username or password"));
        }

        // Fetch entry attributes using the bound user's connection
        let search_res = ldap
            .search(
                &user_dn,
                Scope::Base,
                "(objectClass=*)",
                attrs_to_fetch.clone(),
            )
            .await;
        match search_res {
            Ok(sr) => match sr.success() {
                Ok((rs, _)) => rs.into_iter().next().map(SearchEntry::construct),
                Err(_) => None,
            },
            Err(_) => None,
        }
        .unwrap_or_else(|| SearchEntry {
            dn: user_dn,
            attrs: Default::default(),
            bin_attrs: Default::default(),
        })
    } else {
        // Service Bind + Search mode (recommended)
        if !cfg.bind_dn.trim().is_empty() {
            let svc_pw = bind_password.unwrap_or("");
            let bind_res = ldap
                .simple_bind(cfg.bind_dn.trim(), svc_pw)
                .await
                .map_err(|e| AppError::internal(format!("LDAP service bind failed: {e}")))?;
            if bind_res.rc != 0 {
                let _ = ldap.unbind().await;
                return Err(AppError::internal(format!(
                    "LDAP service bind rejected (rc={})",
                    bind_res.rc
                )));
            }
        }

        if cfg.user_base_dn.trim().is_empty() {
            let _ = ldap.unbind().await;
            return Err(AppError::internal("LDAP user_base_dn is not configured"));
        }

        let filter = build_user_filter(&cfg.user_filter, user_trimmed);
        let (rs, _res) = ldap
            .search(
                cfg.user_base_dn.trim(),
                Scope::Subtree,
                &filter,
                attrs_to_fetch.clone(),
            )
            .await
            .map_err(|e| AppError::internal(format!("LDAP search failed: {e}")))?
            .success()
            .map_err(|e| AppError::internal(format!("LDAP search error: {e}")))?;

        if rs.len() > 1 {
            let _ = ldap.unbind().await;
            return Err(AppError::unauthorized(
                "Ambiguous LDAP user match; contact your administrator",
            ));
        }
        let Some(raw_entry) = rs.into_iter().next() else {
            let _ = ldap.unbind().await;
            return Err(AppError::unauthorized("Invalid LDAP username or password"));
        };
        let found = SearchEntry::construct(raw_entry);

        // Verify password by binding as the located user DN
        let user_bind = ldap
            .simple_bind(&found.dn, password)
            .await
            .map_err(|e| AppError::internal(format!("LDAP user bind failed: {e}")))?;
        if user_bind.rc != 0 {
            let _ = ldap.unbind().await;
            return Err(AppError::unauthorized("Invalid LDAP username or password"));
        }
        found
    };

    let _ = ldap.unbind().await;

    let groups = all_attrs(&entry, &cfg.attr_groups);
    if let Some(ref required) = cfg.allowed_group {
        if !required.trim().is_empty() && !group_matches(&groups, required) {
            return Err(AppError::forbidden(
                "You are not a member of an allowed LDAP group",
            ));
        }
    }
    let is_admin = cfg
        .admin_group
        .as_deref()
        .map(|g| !g.trim().is_empty() && group_matches(&groups, g))
        .unwrap_or(false);

    let resolved_username = first_attr(&entry, &cfg.attr_username)
        .or_else(|| first_attr(&entry, "sAMAccountName"))
        .or_else(|| first_attr(&entry, "uid"))
        .unwrap_or_else(|| user_trimmed.to_string());
    let display_name = first_attr(&entry, &cfg.attr_display_name)
        .or_else(|| first_attr(&entry, "cn"))
        .unwrap_or_else(|| resolved_username.clone());
    let email = first_attr(&entry, &cfg.attr_email).or_else(|| first_attr(&entry, "mail"));

    Ok(ExternalIdentity {
        provider_id: provider_id.to_string(),
        provider_kind: "ldap".to_string(),
        subject: format!("ldap:{provider_id}:{}", entry.dn.to_lowercase()),
        username: resolved_username,
        display_name,
        email,
        groups,
        is_admin,
    })
}

/// Tests connectivity (and optional service bind) against an LDAP / AD server.
pub async fn test_ldap_connection(
    cfg: &LdapProviderConfig,
    bind_password: Option<&str>,
) -> AppResult<serde_json::Value> {
    if cfg.url.trim().is_empty() {
        return Err(AppError::bad_request("LDAP Server URL is required"));
    }
    let settings = build_conn_settings(cfg);
    let (conn, mut ldap) = LdapConnAsync::with_settings(settings, cfg.url.trim())
        .await
        .map_err(|e| AppError::bad_request(format!("LDAP connection failed: {e}")))?;
    ldap3::drive!(conn);

    if !cfg.bind_dn.trim().is_empty() {
        let pw = bind_password.unwrap_or("");
        if pw.is_empty() {
            let _ = ldap.unbind().await;
            return Err(AppError::bad_request(
                "Service Bind DN requires a bind password",
            ));
        }
        let res = ldap
            .simple_bind(cfg.bind_dn.trim(), pw)
            .await
            .map_err(|e| AppError::bad_request(format!("LDAP bind failed: {e}")))?;
        if res.rc != 0 {
            let _ = ldap.unbind().await;
            return Err(AppError::bad_request(format!(
                "LDAP bind rejected (code {}): {}",
                res.rc, res.text
            )));
        }
    }

    if !cfg.user_base_dn.trim().is_empty() {
        let sr = ldap
            .search(
                cfg.user_base_dn.trim(),
                Scope::Base,
                "(objectClass=*)",
                vec!["dn"],
            )
            .await
            .map_err(|e| AppError::bad_request(format!("LDAP base DN check failed: {e}")))?;
        sr.success()
            .map_err(|e| AppError::bad_request(format!("LDAP base DN not accessible: {e}")))?;
    }

    let _ = ldap.unbind().await;
    Ok(serde_json::json!({
        "ok": true,
        "message": "Connected and verified LDAP settings successfully",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ldap_filter_escaping_prevents_injection() {
        let tpl = "(&(objectClass=person)(uid={username}))";
        let f = build_user_filter(tpl, "alice)(|(uid=*");
        assert!(
            f.contains("\\29\\28"),
            "Filter metacharacters must be escaped: {f}"
        );
        assert!(!f.contains("uid=*)"));
    }

    #[test]
    fn test_escape_dn_value() {
        assert_eq!(escape_dn_value("alice"), "alice");
        assert_eq!(escape_dn_value("a,b=c"), "a\\,b\\=c");
        assert_eq!(escape_dn_value("#admin"), "\\#admin");
        assert_eq!(escape_dn_value("ไทย "), "ไทย\\ ");
        assert_eq!(escape_dn_value(" äöü "), "\\ äöü\\ ");
    }
}
