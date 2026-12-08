//! Serialize provider identity reconciliation with inbox synchronization.

use sqlx::PgConnection;
use sqlx::types::Uuid;

/// Lock a provider conversation before taking its thread or message row locks.
///
/// The caller must keep its transaction open for the entire write. Both sync
/// and delivery completion use this order so reconciliation cannot deadlock
/// against a thread upsert followed by a message upsert.
#[tracing::instrument(skip(tx), err)]
pub async fn lock_provider_thread(
    tx: &mut PgConnection,
    link_id: Uuid,
    provider_thread_id: &str,
) -> anyhow::Result<()> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended($1, 0))",
        format!("email_provider_thread:{link_id}:{provider_thread_id}"),
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// Execute the original_thread statement.
pub async fn original_thread(
    tx: &mut PgConnection,
    message_id: Uuid,
    link_id: Uuid,
) -> anyhow::Result<Uuid> {
    let row = sqlx::query_scalar!(
        "SELECT thread_id FROM email_messages WHERE id = $1 AND link_id = $2",
        message_id,
        link_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    Ok(row)
}

/// Execute the canonical_thread statement.
/// Checks `email_threads` first, then `email_thread_provider_aliases` within the same mailbox.
pub async fn canonical_thread(
    tx: &mut PgConnection,
    link_id: Uuid,
    provider_thread_id: &str,
) -> anyhow::Result<Option<Uuid>> {
    let row = sqlx::query_scalar!(
        "SELECT id FROM email_threads WHERE link_id = $1 AND provider_id = $2 FOR UPDATE",
        link_id,
        provider_thread_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if row.is_some() {
        return Ok(row);
    }
    // PRIVATE-HOOK: email_reply_subject:canonical-thread-alias
    let aliased = sqlx::query_scalar!(
        r#"SELECT t.id
           FROM email_thread_provider_aliases a
           JOIN email_threads t ON t.id = a.thread_id
           WHERE a.link_id = $1 AND a.provider_thread_id = $2
           FOR UPDATE OF t"#,
        link_id,
        provider_thread_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    Ok(aliased)
}

/// Record a secondary provider thread ID alias for an existing Macro thread in the same mailbox.
// PRIVATE-HOOK: email_reply_subject:record-alias
pub async fn record_provider_thread_alias(
    tx: &mut PgConnection,
    link_id: Uuid,
    provider_thread_id: &str,
    thread_id: Uuid,
) -> anyhow::Result<()> {
    sqlx::query!(
        r#"INSERT INTO email_thread_provider_aliases (link_id, provider_thread_id, thread_id)
           SELECT $1, $2, $3
           WHERE NOT EXISTS (
               SELECT 1 FROM email_threads WHERE link_id = $1 AND provider_id = $2
           )
           ON CONFLICT (link_id, provider_thread_id) DO NOTHING"#,
        link_id,
        provider_thread_id,
        thread_id,
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Extract bare Message-IDs from `In-Reply-To` and `References` headers in `headers_json`.
// PRIVATE-HOOK: email_reply_subject:extract-reply-message-ids
pub fn extract_reply_message_ids(headers_json: Option<&serde_json::Value>) -> Vec<String> {
    const MAX_IDS: usize = 32;
    let Some(headers) = headers_json else {
        return Vec::new();
    };
    let mut raw_values = Vec::new();
    if let Some(arr) = headers.as_array() {
        for item in arr {
            let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            if name.eq_ignore_ascii_case("In-Reply-To") || name.eq_ignore_ascii_case("References") {
                if let Some(val) = item.get("value").and_then(|v| v.as_str()) {
                    raw_values.push(val);
                }
            }
        }
    } else if let Some(obj) = headers.as_object() {
        for (name, val) in obj {
            if (name.eq_ignore_ascii_case("In-Reply-To") || name.eq_ignore_ascii_case("References"))
                && let Some(s) = val.as_str()
            {
                raw_values.push(s);
            }
        }
    }
    let mut ids = Vec::new();
    // Prefer In-Reply-To / latest References tokens (reverse order of appearance).
    for val in raw_values.into_iter().rev() {
        for token in val.split_whitespace().rev() {
            let bare = token.trim_matches(|c: char| c == '<' || c == '>' || c == ',');
            if !bare.is_empty() && bare.contains('@') && !ids.iter().any(|x| x == bare) {
                ids.push(bare.to_owned());
                if ids.len() >= MAX_IDS {
                    return ids;
                }
            }
        }
    }
    ids
}

/// Resolve an existing Macro thread within the same mailbox using RFC `In-Reply-To` / `References`.
/// Never guesses by subject or contacts.
// PRIVATE-HOOK: email_reply_subject:resolve-by-reply-headers
pub async fn resolve_thread_by_reply_headers(
    tx: &mut PgConnection,
    link_id: Uuid,
    headers_json: Option<&serde_json::Value>,
) -> anyhow::Result<Option<Uuid>> {
    let ids = extract_reply_message_ids(headers_json);
    if ids.is_empty() {
        return Ok(None);
    }
    let row = sqlx::query_scalar!(
        r#"SELECT thread_id
           FROM email_messages
           WHERE link_id = $1 AND global_id = ANY($2)
           ORDER BY COALESCE(internal_date_ts, created_at) DESC, id DESC
           LIMIT 1"#,
        link_id,
        &ids,
    )
    .fetch_optional(&mut *tx)
    .await?;
    Ok(row)
}

/// Normalize a subject by stripping leading `Re:` / `Fwd:` / `Fw:` prefixes for comparison.
// PRIVATE-HOOK: email_reply_subject:normalize-subject
pub fn normalize_subject_for_threading(subject: Option<&str>) -> String {
    let mut s = subject.unwrap_or("").trim();
    loop {
        let lower = s.to_ascii_lowercase();
        let rest = if lower.starts_with("re:") {
            &s[3..]
        } else if lower.starts_with("fwd:") {
            &s[4..]
        } else if lower.starts_with("fw:") {
            &s[3..]
        } else {
            break;
        };
        s = rest.trim_start();
    }
    s.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_subject_strips_reply_and_forward_prefixes() {
        assert_eq!(normalize_subject_for_threading(Some("Re: Hello")), "Hello");
        assert_eq!(
            normalize_subject_for_threading(Some("  RE: Fwd: fw: Hello World ")),
            "Hello World"
        );
        assert_eq!(
            normalize_subject_for_threading(Some("New Subject")),
            "New Subject"
        );
        assert_eq!(normalize_subject_for_threading(None), "");
    }

    #[test]
    fn extract_reply_message_ids_reads_array_and_object_headers_in_reply_order() {
        let arr = serde_json::json!([
            { "name": "Subject", "value": "Re: New" },
            { "name": "References", "value": "<root@a.com> <mid@a.com>" },
            { "name": "In-Reply-To", "value": "<parent@a.com>" }
        ]);
        assert_eq!(
            extract_reply_message_ids(Some(&arr)),
            vec!["parent@a.com", "mid@a.com", "root@a.com"]
        );

        let obj = serde_json::json!({
            "In-Reply-To": "<only@b.com>"
        });
        assert_eq!(extract_reply_message_ids(Some(&obj)), vec!["only@b.com"]);
    }
}

/// Execute the move_message_thread statement.
pub async fn move_message_thread(
    tx: &mut PgConnection,
    message_id: Uuid,
    link_id: Uuid,
    canonical: Uuid,
) -> anyhow::Result<()> {
    sqlx::query!(
        "UPDATE email_messages SET thread_id = $3, updated_at = NOW() WHERE id = $1 AND link_id = $2",
        message_id,
        link_id,
        canonical,
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Execute the move_attempt_thread statement.
pub async fn move_attempt_thread(
    tx: &mut PgConnection,
    message_id: Uuid,
    link_id: Uuid,
    canonical: Uuid,
) -> anyhow::Result<()> {
    sqlx::query!(
        "UPDATE email_send_attempts SET thread_id = $3 WHERE message_id = $1 AND link_id = $2",
        message_id,
        link_id,
        canonical,
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Execute the original_thread_empty statement.
pub async fn original_thread_empty(tx: &mut PgConnection, original: Uuid) -> anyhow::Result<bool> {
    let row = sqlx::query_scalar!(
        r#"SELECT NOT EXISTS(SELECT 1 FROM email_messages WHERE thread_id = $1) AS "empty!""#,
        original,
    )
    .fetch_one(&mut *tx)
    .await?;
    Ok(row)
}

/// Execute the redirect_thread_aliases statement.
pub async fn redirect_thread_aliases(
    tx: &mut PgConnection,
    link_id: Uuid,
    original: Uuid,
    canonical: Uuid,
) -> anyhow::Result<()> {
    sqlx::query!(
        r#"UPDATE email_thread_client_ids SET thread_id = $3, created_at = NOW()
               WHERE link_id = $1 AND thread_id = $2"#,
        link_id,
        original,
        canonical,
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Execute the redirect_original_thread statement.
pub async fn redirect_original_thread(
    tx: &mut PgConnection,
    original: Uuid,
    link_id: Uuid,
    canonical: Uuid,
) -> anyhow::Result<()> {
    sqlx::query!(
        r#"INSERT INTO email_thread_client_ids (client_id, link_id, thread_id)
               VALUES ($1, $2, $3) ON CONFLICT (link_id, client_id)
               DO UPDATE SET thread_id = EXCLUDED.thread_id, created_at = NOW()"#,
        original,
        link_id,
        canonical,
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}
