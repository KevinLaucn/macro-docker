//! Realtime UI notification after the official service counts a pixel fetch.
use super::ApiContextExt;
use crate::api::context::ApiContext;
use tracing::Instrument;

/// Notification failure must not affect the official pixel response or count.
pub fn notify_open(ctx: &ApiContext, token: &str) {
    let db = ctx.db().clone();
    let internal_api_key = ctx.internal_api_key.to_string();
    let token = token.to_owned();
    tokio::spawn(
        async move {
            if let Err(error) = broadcast_open_event(&db, &internal_api_key, &token).await {
                tracing::warn!(?error, "Failed to broadcast official email open");
            }
        }
        .in_current_span(),
    );
}

#[tracing::instrument(skip_all, err)]
async fn broadcast_open_event(
    db: &sqlx::PgPool,
    internal_api_key: &str,
    token: &str,
) -> anyhow::Result<()> {
    let Some(open) = email_db_client::read_receipts::opened_receipt(db, token).await? else {
        return Ok(());
    };
    if open.user_ids.is_empty() {
        return Ok(());
    }
    let entities = open
        .user_ids
        .into_iter()
        .map(|id| entity_kind::EntityType::User.with_entity_string(id))
        .collect();
    let payload = serde_json::json!({
        "messageId": open.message_id,
        "threadId": open.thread_id,
        "openCount": open.open_count,
        "firstOpenedAt": open.first_opened_at,
        "lastOpenedAt": open.last_opened_at,
    });
    let url = service_urls::ConnectionGatewayUrl::new()?;
    connection_gateway_client::client::ConnectionGatewayClient::new(
        internal_api_key.to_owned(),
        url.to_string(),
    )
    .batch_send_message("email_read_receipt_opened".to_owned(), payload, entities)
    .await?;
    Ok(())
}
