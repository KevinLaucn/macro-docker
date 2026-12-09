//! Read-receipt status query endpoint for sent messages.

use std::collections::HashSet;

use anyhow::Context;
use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use macro_authorization_inbound::{MacroAuthorizationExtractor, UserOrInternal};
use serde::Serialize;
use sqlx::types::Uuid;

use super::ApiContextExt;
use crate::api::context::{ApiContext, AuthorizationService};

#[cfg(test)]
mod test;

pub use email_db_client::read_receipts::{ReadReceiptStatus, ThreadReadReceiptStatus};

#[derive(Debug, Clone, Serialize)]
pub struct ReadReceiptStatusesResponse {
    pub statuses: Vec<ReadReceiptStatus>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadReadReceiptStatusesResponse {
    pub statuses: Vec<ThreadReadReceiptStatus>,
}

pub const MAX_BATCH_SIZE: usize = 200;

#[derive(Debug, thiserror::Error)]
pub enum ReadReceiptStatusError {
    #[error("Batch size {0} exceeds maximum allowed size of {1}")]
    BatchTooLarge(usize, usize),
    #[error("Database query error")]
    Query(#[from] anyhow::Error),
}

impl IntoResponse for ReadReceiptStatusError {
    fn into_response(self) -> Response {
        match self {
            Self::BatchTooLarge(..) => (StatusCode::BAD_REQUEST, self.to_string()).into_response(),
            Self::Query(_) => {
                tracing::error!(error = ?self, "read receipt status query failed");
                (StatusCode::INTERNAL_SERVER_ERROR, self.to_string()).into_response()
            }
        }
    }
}

#[tracing::instrument(skip(ctx, authorization, ids), fields(user_id = authorization.authorization.user.user_context.user_id))]
pub async fn batch_handler(
    State(ctx): State<ApiContext>,
    authorization: MacroAuthorizationExtractor<AuthorizationService, UserOrInternal>,
    Json(ids): Json<Vec<Uuid>>,
) -> Result<Json<ReadReceiptStatusesResponse>, ReadReceiptStatusError> {
    if ids.len() > MAX_BATCH_SIZE {
        return Err(ReadReceiptStatusError::BatchTooLarge(
            ids.len(),
            MAX_BATCH_SIZE,
        ));
    }

    if ids.is_empty() {
        return Ok(Json(ReadReceiptStatusesResponse {
            statuses: Vec::new(),
        }));
    }

    let link_ids: HashSet<Uuid> = email_db_client::links::get::fetch_inboxes_for_macro_id(
        ctx.db(),
        &authorization.authorization.user.user_context.user_id,
    )
    .await
    .context("unable to fetch inboxes for user")?
    .into_iter()
    .map(|l| l.id)
    .collect();

    if link_ids.is_empty() {
        return Ok(Json(ReadReceiptStatusesResponse {
            statuses: Vec::new(),
        }));
    }

    let link_id_vec: Vec<Uuid> = link_ids.into_iter().collect();

    let statuses = email_db_client::read_receipts::receipt_statuses(ctx.db(), &ids, &link_id_vec)
        .await
        .context("unable to fetch read receipt statuses")?;

    Ok(Json(ReadReceiptStatusesResponse { statuses }))
}

#[tracing::instrument(skip(ctx, authorization, ids), fields(user_id = authorization.authorization.user.user_context.user_id))]
pub async fn thread_batch_handler(
    State(ctx): State<ApiContext>,
    authorization: MacroAuthorizationExtractor<AuthorizationService, UserOrInternal>,
    Json(ids): Json<Vec<Uuid>>,
) -> Result<Json<ThreadReadReceiptStatusesResponse>, ReadReceiptStatusError> {
    if ids.len() > MAX_BATCH_SIZE {
        return Err(ReadReceiptStatusError::BatchTooLarge(
            ids.len(),
            MAX_BATCH_SIZE,
        ));
    }

    if ids.is_empty() {
        return Ok(Json(ThreadReadReceiptStatusesResponse {
            statuses: Vec::new(),
        }));
    }

    let link_ids: HashSet<Uuid> = email_db_client::links::get::fetch_inboxes_for_macro_id(
        ctx.db(),
        &authorization.authorization.user.user_context.user_id,
    )
    .await
    .context("unable to fetch inboxes for user")?
    .into_iter()
    .map(|l| l.id)
    .collect();

    if link_ids.is_empty() {
        return Ok(Json(ThreadReadReceiptStatusesResponse {
            statuses: Vec::new(),
        }));
    }

    let link_id_vec: Vec<Uuid> = link_ids.into_iter().collect();

    let statuses = email_db_client::read_receipts::thread_statuses(ctx.db(), &ids, &link_id_vec)
        .await
        .context("unable to fetch thread read receipt statuses")?;

    Ok(Json(ThreadReadReceiptStatusesResponse { statuses }))
}
