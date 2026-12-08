//! Notification projection of the official receipt, without a second counter.
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use sqlx::types::Uuid;

#[cfg(test)]
#[path = "messages/test.rs"]
mod test;

pub struct OpenedReceipt {
    pub message_id: Uuid,
    pub thread_id: Uuid,
    pub open_count: i32,
    pub first_opened_at: Option<DateTime<Utc>>,
    pub last_opened_at: Option<DateTime<Utc>>,
    pub user_ids: Vec<String>,
}

/// The unique token index bounds this to one receipt and its inbox's users.
#[tracing::instrument(skip_all, err)]
pub async fn opened_receipt(pool: &PgPool, token: &str) -> anyhow::Result<Option<OpenedReceipt>> {
    Ok(sqlx::query_as!(
        OpenedReceipt,
        r#"SELECT r.message_id, m.thread_id, r.open_count,
                  r.first_opened_at, r.last_opened_at,
                  ARRAY(SELECT macro_id FROM email_links WHERE id = m.link_id
                        UNION
                        SELECT primary_macro_id FROM macro_user_links WHERE link_id = m.link_id)
                    AS "user_ids!"
           FROM email_message_read_receipts r
           JOIN email_messages m ON m.id = r.message_id
           WHERE r.token = $1 AND m.is_sent AND NOT m.is_draft AND r.open_count > 0"#,
        token,
    )
    .fetch_optional(pool)
    .await?)
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadReceiptStatus {
    pub message_id: Uuid,
    pub first_opened_at: Option<DateTime<Utc>>,
    pub last_opened_at: Option<DateTime<Utc>>,
    pub open_count: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadReadReceiptStatus {
    pub thread_id: Uuid,
    pub latest_sent_message_id: Uuid,
    pub latest_message_id: Uuid,
    pub is_last_message_sent: bool,
    pub is_opened: bool,
    pub open_count: i32,
    pub first_opened_at: Option<DateTime<Utc>>,
    pub last_opened_at: Option<DateTime<Utc>>,
}

pub async fn receipt_statuses(
    pool: &PgPool,
    ids: &[Uuid],
    links: &[Uuid],
) -> anyhow::Result<Vec<ReadReceiptStatus>> {
    Ok(sqlx::query_as!(
        ReadReceiptStatus,
        r#"SELECT r.message_id, r.first_opened_at, r.last_opened_at, r.open_count
           FROM email_message_read_receipts r
           JOIN email_messages m ON m.id = r.message_id
           WHERE m.id = ANY($1) AND m.link_id = ANY($2)
             AND m.is_sent AND NOT m.is_draft"#,
        ids,
        links,
    )
    .fetch_all(pool)
    .await?)
}

pub async fn thread_statuses(
    pool: &PgPool,
    ids: &[Uuid],
    links: &[Uuid],
) -> anyhow::Result<Vec<ThreadReadReceiptStatus>> {
    let mut tx = pool.begin().await?;
    sqlx::query!("SET LOCAL statement_timeout = '15s'")
        .execute(&mut *tx)
        .await?;
    let statuses = sqlx::query_as!(
        ThreadReadReceiptStatus,
        r#"SELECT m.thread_id, m.id AS latest_sent_message_id, m.id AS latest_message_id,
                  true AS "is_last_message_sent!", (COALESCE(r.open_count, 0) > 0) AS "is_opened!",
                  COALESCE(r.open_count, 0) AS "open_count!", r.first_opened_at, r.last_opened_at
           FROM unnest($1::uuid[]) AS requested(thread_id)
           CROSS JOIN LATERAL (
               SELECT id, thread_id FROM email_messages
               WHERE thread_id = requested.thread_id AND link_id = ANY($2)
                 AND is_sent AND NOT is_draft
               ORDER BY COALESCE(internal_date_ts, sent_at, created_at) DESC, id DESC LIMIT 1
           ) m
           LEFT JOIN email_message_read_receipts r ON r.message_id = m.id"#,
        ids,
        links,
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(statuses)
}
