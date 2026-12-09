pub(crate) mod eml;
pub(crate) mod get;
pub(crate) mod labels;
pub(crate) mod tracking;

use axum::Router;
use axum::routing::{get, patch, post};
use email_inbound::axum::send_router::send_router;

use crate::api::ApiContext;

pub fn router(_state: ApiContext) -> Router<ApiContext> {
    // Every route resolves its own inbox — send via EmailLinkExtractor, label
    // batch from the messages, and the reads union across the caller's inboxes —
    // so none carry the single-inbox X-Email-Link-Id middleware.
    Router::new()
        .merge(send_router::<
            ApiContext,
            crate::api::context::EmailSvc,
            crate::api::context::AuthorizationService,
        >())
        .route("/labels", patch(labels::handler))
        .route("/batch", post(get::batch_handler))
        // PRIVATE-HOOK: read_receipts:messages_router
        .merge(crate::features::read_receipts::messages_router())
        // PRIVATE-HOOK: inline_cid_images:messages_router
        .merge(crate::features::inline_cid_images::messages_router())
        .route("/{id}", get(get::handler))
        .route("/{id}/eml", get(eml::handler))
}
