use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use email_core::{
    draft_attachments::AttachmentError,
    mailbox::{MailboxError, projection::MailboxAttachmentAccess},
};
use macro_authorization_inbound::{MacroAuthorizationExtractor, UserOrInternal};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::api::context::{ApiContext, AuthorizationService};
use crate::util::gmail::send::inline_cid_images::sfs::{
    MAX_TOTAL_ATTACHMENT_BYTES, detect_image_format,
};

#[derive(Debug, Deserialize)]
pub struct RepairCidImageRequest {
    pub attachment_id: Option<Uuid>,
    pub content_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RepairCidImageResponse {
    pub attachment_id: Uuid,
    pub content_id: Option<String>,
    pub sfs_id: Uuid,
    pub sfs_url: String,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    message: String,
}

fn json_error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(ErrorBody {
            message: message.into(),
        }),
    )
        .into_response()
}

pub(crate) fn normalize_cid(raw: &str) -> String {
    raw.trim()
        .strip_prefix("cid:")
        .or_else(|| raw.trim().strip_prefix("CID:"))
        .unwrap_or(raw.trim())
        .trim_matches(['<', '>'])
        .trim()
        .to_string()
}

fn per_attachment_lock(attachment_id: Uuid) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<std::sync::Mutex<HashMap<Uuid, Arc<Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard
        .entry(attachment_id)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

fn build_public_sfs_url(sfs_id: Uuid) -> String {
    let base = std::env::var("OVERRIDE_STATIC_FILE_PUBLIC_URL")
        .ok()
        .or_else(|| std::env::var("STATIC_FILE_PUBLIC_URL").ok())
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty());

    match base {
        Some(prefix) => format!("{prefix}/file/{sfs_id}"),
        None => format!("/static-file/file/{sfs_id}"),
    }
}

/// Exposes the manual CID image repair endpoint under `/email/messages`.
pub fn messages_router() -> Router<ApiContext> {
    Router::new().route("/{id}/cid-images/repair", post(repair_handler))
}

#[tracing::instrument(skip(ctx, authorization, body), fields(message_id = %message_id))]
pub async fn repair_handler(
    State(ctx): State<ApiContext>,
    authorization: MacroAuthorizationExtractor<AuthorizationService, UserOrInternal>,
    Path(message_id): Path<Uuid>,
    Json(body): Json<RepairCidImageRequest>,
) -> Result<Json<RepairCidImageResponse>, Response> {
    let normalized_cid = body
        .content_id
        .as_deref()
        .map(normalize_cid)
        .filter(|v| !v.is_empty());

    if body.attachment_id.is_none() && normalized_cid.is_none() {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "attachment_id or content_id is required",
        ));
    }

    let db = &ctx.attachment_reads.files.db;
    let attachment_id = resolve_attachment_id(
        db,
        message_id,
        body.attachment_id,
        normalized_cid.as_deref(),
    )
    .await?
    .ok_or_else(|| json_error(StatusCode::NOT_FOUND, "matching attachment not found"))?;

    let lock = per_attachment_lock(attachment_id);
    let _guard = lock.lock().await;

    let actor = &authorization.authorization.user.macro_user_id;
    let record = ctx
        .attachment_reads
        .authorize(actor, attachment_id)
        .await
        .map_err(|err| match err {
            AttachmentError::NotFound => json_error(StatusCode::NOT_FOUND, "attachment not found"),
            AttachmentError::Forbidden => {
                json_error(StatusCode::FORBIDDEN, "forbidden to access attachment")
            }
            _ => json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed to authorize attachment",
            ),
        })?;

    if record.message_id != message_id {
        return Err(json_error(
            StatusCode::NOT_FOUND,
            "attachment does not belong to this message",
        ));
    }
    if record.attachment.reference_url.is_some() {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "linked external attachments cannot be repaired via CID",
        ));
    }

    let provider_attachment_id = record
        .attachment
        .provider_id
        .as_deref()
        .ok_or_else(|| json_error(StatusCode::NOT_FOUND, "attachment has no provider ID"))?;

    let bytes = ctx
        .attachment_reads
        .provider
        .download(
            record.link.provider,
            record.mailbox,
            &record.message_provider_id,
            provider_attachment_id,
        )
        .await
        .map_err(|err| match err {
            MailboxError::Provider(api_err) => {
                tracing::warn!(error = ?api_err, %attachment_id, "provider download failed during CID repair");
                json_error(StatusCode::BAD_GATEWAY, "failed to download image from mail provider")
            }
            other => {
                tracing::warn!(error = ?other, %attachment_id, "internal download error during CID repair");
                json_error(StatusCode::INTERNAL_SERVER_ERROR, "failed to download image")
            }
        })?;

    if bytes.len() > MAX_TOTAL_ATTACHMENT_BYTES {
        return Err(json_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "image exceeds maximum allowed attachment size",
        ));
    }

    let content_type = match detect_image_format(&bytes) {
        Ok((mime, _)) => mime.to_string(),
        Err(err) => {
            let fallback = record
                .attachment
                .mime_type
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if fallback.starts_with("image/") && !bytes.is_empty() {
                fallback
            } else {
                return Err(json_error(StatusCode::UNPROCESSABLE_ENTITY, err));
            }
        }
    };

    let sfs_response = ctx
        .attachment_reads
        .files
        .sfs
        .put_file_with_bytes("a", bytes::Bytes::from(bytes), content_type)
        .await
        .map_err(|err| {
            tracing::error!(error = ?err, %attachment_id, "failed to upload repaired CID image to SFS");
            json_error(StatusCode::BAD_GATEWAY, "failed to upload repaired image to SFS")
        })?;

    let new_sfs_id = Uuid::parse_str(&sfs_response.id).map_err(|err| {
        tracing::error!(error = ?err, raw = %sfs_response.id, "invalid SFS UUID returned");
        json_error(StatusCode::BAD_GATEWAY, "invalid SFS response ID")
    })?;

    replace_attachment_sfs(db, attachment_id, new_sfs_id)
        .await
        .map_err(|err| {
            tracing::error!(error = ?err, %attachment_id, %new_sfs_id, "failed to persist repaired SFS ID");
            json_error(StatusCode::INTERNAL_SERVER_ERROR, "failed to save repaired image ID")
        })?;

    Ok(Json(RepairCidImageResponse {
        attachment_id,
        content_id: record.attachment.content_id.clone(),
        sfs_id: new_sfs_id,
        sfs_url: build_public_sfs_url(new_sfs_id),
    }))
}

async fn resolve_attachment_id(
    db: &sqlx::PgPool,
    message_id: Uuid,
    attachment_id: Option<Uuid>,
    normalized_cid: Option<&str>,
) -> Result<Option<Uuid>, Response> {
    if let Some(id) = attachment_id {
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM email_attachments WHERE id = $1 AND message_id = $2 LIMIT 1",
        )
        .bind(id)
        .bind(message_id)
        .fetch_optional(db)
        .await
        .map_err(|err| {
            tracing::error!(error = ?err, "failed to query attachment by id");
            json_error(StatusCode::INTERNAL_SERVER_ERROR, "database error")
        })?;
        return Ok(found);
    }

    let Some(target_cid) = normalized_cid else {
        return Ok(None);
    };

    let rows: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, content_id FROM email_attachments WHERE message_id = $1 AND content_id IS NOT NULL",
    )
    .bind(message_id)
    .fetch_all(db)
    .await
    .map_err(|err| {
        tracing::error!(error = ?err, "failed to query attachments by message_id");
        json_error(StatusCode::INTERNAL_SERVER_ERROR, "database error")
    })?;

    let matched = rows
        .into_iter()
        .find(|(_, cid)| {
            cid.as_deref()
                .is_some_and(|raw| normalize_cid(raw).eq_ignore_ascii_case(target_cid))
        })
        .map(|(id, _)| id);

    Ok(matched)
}

async fn replace_attachment_sfs(
    db: &sqlx::PgPool,
    attachment_id: Uuid,
    sfs_id: Uuid,
) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM email_attachments_sfs WHERE attachment_id = $1")
        .bind(attachment_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO email_attachments_sfs (id, attachment_id, sfs_id) VALUES ($1, $2, $3)")
        .bind(macro_uuid::generate_uuid_v7())
        .bind(attachment_id)
        .bind(sfs_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
