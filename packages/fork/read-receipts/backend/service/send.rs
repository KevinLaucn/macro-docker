//! Strip historical pixels before the official delivery materializer adds its pixel.

use anyhow::Context;

use email_types::service::message::MessageToSend;

/// Compatibility cleanup only. New tracking is owned by `ReadReceiptService`.
#[tracing::instrument(skip(message_to_send))]
pub fn strip_quoted_tracking_pixels(message_to_send: &mut MessageToSend) {
    let _ = try_strip_quoted_tracking_pixels(message_to_send).inspect_err(|error| {
        tracing::warn!(
            ?error,
            message_db_id = ?message_to_send.db_id,
            "Failed to strip historical tracking pixels"
        );
    });
}

fn try_strip_quoted_tracking_pixels(message_to_send: &mut MessageToSend) -> anyhow::Result<()> {
    let Some(html) = message_to_send.body_html.as_deref() else {
        return Ok(());
    };

    let internal_url = service_urls::EmailServiceUrl::new()
        .context("unable to resolve email service base url")?
        .to_string();

    // In self-hosted Docker environments the internal service URL
    // (e.g. http://email-service:8080) is unreachable from the internet.
    // EMAIL_SERVICE_PUBLIC_URL provides the publicly reachable origin so
    // tracking pixels embedded in outgoing emails can be fetched by
    // recipient mail clients.
    let public_url = macro_env_var::maybe_read_env("EMAIL_SERVICE_PUBLIC_URL")
        .unwrap_or_else(|| internal_url.clone());

    // Strip existing Macro tracking pixels using both the internal and
    // public URLs so we catch pixels from either origin in quoted replies.
    let mut new_html = email_utils::read_receipts::strip_open_tracking_pixels(html, &internal_url);
    if public_url != internal_url {
        new_html = email_utils::read_receipts::strip_open_tracking_pixels(&new_html, &public_url);
    }

    message_to_send.body_html = Some(new_html);

    Ok(())
}
