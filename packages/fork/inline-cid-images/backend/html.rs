use std::collections::HashSet;

use lol_html::{RewriteStrSettings, element, rewrite_str};
use url::Url;
use uuid::Uuid;

/// A deduplicated SFS image reference discovered in an HTML email body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineImageRef {
    pub file_id: Uuid,
    pub cid: String,
}

const ALLOWED_ORIGIN_ENV_VARS: &[&str] = &[
    "SFS_PUBLIC_URL",
    "WEB_APP_URL",
    "EMAIL_SERVICE_PUBLIC_URL",
    "SFS_URL",
];

const TRACKING_PATH_MARKERS: &[&str] = &["/t/o/", "/email/t/o/", "/opens/", "/email/opens/"];

/// Collects lowercase hostnames from configured public/internal origin env vars.
pub fn collect_allowed_hosts_from_env() -> Vec<String> {
    let mut hosts = Vec::new();
    let mut seen = HashSet::new();
    for var in ALLOWED_ORIGIN_ENV_VARS {
        let Ok(raw) = std::env::var(var) else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed = Url::parse(trimmed)
            .ok()
            .or_else(|| Url::parse(&format!("https://{trimmed}")).ok());
        if let Some(host) = parsed.and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase())) {
            if seen.insert(host.clone()) {
                hosts.push(host);
            }
        }
    }
    hosts
}

/// Extracts a whitelisted SFS file UUID from an `<img src="...">` attribute value.
///
/// Explicitly returns `None` for:
/// - `cid:` and `data:` URLs (idempotent)
/// - Open-tracking pixel URLs (`/t/o/`, `/email/t/o/`, `/opens/`, `/email/opens/`)
/// - Any third-party or unconfigured origin URL (prevents SSRF)
pub fn extract_whitelisted_sfs_file_id(src: &str, allowed_hosts: &[String]) -> Option<Uuid> {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("cid:") || lower.starts_with("data:") {
        return None;
    }

    if TRACKING_PATH_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
    {
        return None;
    }

    let path = if trimmed.starts_with('/') && !trimmed.starts_with("//") {
        trimmed
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .to_string()
    } else {
        let parsed = Url::parse(trimmed).ok()?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return None;
        }
        let host = parsed.host_str()?.to_ascii_lowercase();
        if !allowed_hosts
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(&host))
        {
            return None;
        }
        parsed.path().to_string()
    };

    let lower_path = path.to_ascii_lowercase();
    if TRACKING_PATH_MARKERS
        .iter()
        .any(|marker| lower_path.contains(marker))
    {
        return None;
    }

    let id_str = path
        .strip_prefix("/static-file/file/")
        .or_else(|| path.strip_prefix("/file/"))?;

    if id_str.contains('/') {
        return None;
    }

    Uuid::parse_str(id_str).ok()
}

/// Formats the deterministic RFC 2392 Content-ID for an SFS file UUID.
pub fn content_id_for_file(file_id: Uuid) -> String {
    format!("sfs-{file_id}@macro.inline")
}

/// Rewrites whitelisted SFS `<img src="...">` attributes to `cid:sfs-<uuid>@macro.inline`.
///
/// Preserves all other attributes on `<img>` tags and deduplicates repeated references
/// to the same `file_id` while preserving first-seen order.
pub fn rewrite_sfs_images_in_html(
    html: &str,
    allowed_hosts: &[String],
) -> Result<(String, Vec<InlineImageRef>), String> {
    let mut seen = HashSet::new();
    let mut refs = Vec::new();

    let rewritten = rewrite_str(
        html,
        RewriteStrSettings {
            element_content_handlers: vec![element!("img[src]", |el| {
                if let Some(src) = el.get_attribute("src") {
                    if let Some(file_id) = extract_whitelisted_sfs_file_id(&src, allowed_hosts) {
                        let cid = content_id_for_file(file_id);
                        if seen.insert(file_id) {
                            refs.push(InlineImageRef {
                                file_id,
                                cid: cid.clone(),
                            });
                        }
                        el.set_attribute("src", &format!("cid:{cid}"))?;
                    }
                }
                Ok(())
            })],
            ..RewriteStrSettings::new()
        },
    )
    .map_err(|err| format!("failed to rewrite inline SFS images in HTML: {err}"))?;

    Ok((rewritten, refs))
}
