use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

use email_types::service::attachment::AttachmentToSend;
use email_types::service::message::MessageToSend;
use futures::stream::{self, StreamExt};
use uuid::Uuid;

pub mod html;
pub mod sfs;

#[cfg(test)]
mod test;

const MAX_CONCURRENT_SFS_FETCHES: usize = 4;

/// Rewrites whitelisted SFS `<img>` URLs in `message.body_html` to `cid:` references
/// and appends the corresponding inline attachments to `message.attachments`.
///
/// Fails closed on SFS read errors, invalid image bytes, or total attachment size overflow.
pub async fn inline_sfs_images_for_send(message: &mut MessageToSend) -> Result<(), String> {
    let allowed_hosts = html::collect_allowed_hosts_from_env();
    let has_candidate = message
        .body_html
        .as_deref()
        .is_some_and(|h| h.contains("/file/"));
    if !has_candidate {
        return Ok(());
    }

    let client = sfs::build_sfs_client()?;
    inline_sfs_images_with_fetcher(message, &allowed_hosts, |file_id, max_bytes| {
        let client = client.clone();
        Box::pin(async move { sfs::fetch_sfs_image_bytes(&client, file_id, max_bytes).await })
    })
    .await
}

/// Core implementation with an injectable async fetcher for offline unit testing.
pub async fn inline_sfs_images_with_fetcher<F>(
    message: &mut MessageToSend,
    allowed_hosts: &[String],
    fetcher: F,
) -> Result<(), String>
where
    F: Fn(Uuid, usize) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, String>> + Send>>,
{
    let Some(body_html) = message.body_html.as_deref() else {
        return Ok(());
    };
    if body_html.is_empty() {
        return Ok(());
    }

    let (rewritten_html, image_refs) = html::rewrite_sfs_images_in_html(body_html, allowed_hosts)?;
    if image_refs.is_empty() {
        return Ok(());
    }

    let mut total_bytes: usize = message
        .attachments
        .as_ref()
        .map(|list| list.iter().map(|a| a.data.len()).sum())
        .unwrap_or(0);

    if total_bytes > sfs::MAX_TOTAL_ATTACHMENT_BYTES {
        return Err(format!(
            "total attachment size ({total_bytes} bytes) exceeds limit of {} bytes",
            sfs::MAX_TOTAL_ATTACHMENT_BYTES
        ));
    }

    let existing_cids: HashSet<String> = message
        .attachments
        .as_ref()
        .map(|list| {
            list.iter()
                .filter_map(|a| a.content_id.as_ref().map(|c| c.to_ascii_lowercase()))
                .collect()
        })
        .unwrap_or_default();

    let pending_refs: Vec<_> = image_refs
        .into_iter()
        .filter(|img| !existing_cids.contains(&img.cid.to_ascii_lowercase()))
        .collect();

    if pending_refs.is_empty() {
        message.body_html = Some(rewritten_html);
        return Ok(());
    }

    let max_per_fetch = sfs::MAX_TOTAL_ATTACHMENT_BYTES.saturating_sub(total_bytes);
    if max_per_fetch == 0 {
        return Err(format!(
            "inline image {} exceeds total attachment size limit of {} bytes",
            pending_refs[0].file_id,
            sfs::MAX_TOTAL_ATTACHMENT_BYTES
        ));
    }

    let fetched_results = stream::iter(pending_refs.into_iter().map(|img| {
        let fut = fetcher(img.file_id, max_per_fetch);
        async move {
            let bytes = fut.await?;
            Ok::<_, String>((img, bytes))
        }
    }))
    .buffer_unordered(MAX_CONCURRENT_SFS_FETCHES)
    .collect::<Vec<_>>()
    .await;

    let mut new_inline_attachments = Vec::with_capacity(fetched_results.len());
    for result in fetched_results {
        let (img, bytes) = result?;
        let (content_type, ext) = sfs::detect_image_format(&bytes)
            .map_err(|err| format!("invalid inline image {}: {err}", img.file_id))?;

        total_bytes = total_bytes
            .checked_add(bytes.len())
            .ok_or_else(|| "attachment size calculation overflowed".to_string())?;
        if total_bytes > sfs::MAX_TOTAL_ATTACHMENT_BYTES {
            return Err(format!(
                "total attachment size ({total_bytes} bytes) exceeds limit of {} bytes after adding inline image {}",
                sfs::MAX_TOTAL_ATTACHMENT_BYTES,
                img.file_id
            ));
        }

        new_inline_attachments.push(AttachmentToSend {
            content_id: Some(img.cid),
            is_inline: true,
            file_name: format!("inline-{}.{ext}", img.file_id),
            content_type: content_type.to_string(),
            data: bytes,
        });
    }

    message.body_html = Some(rewritten_html);
    message
        .attachments
        .get_or_insert_with(Vec::new)
        .extend(new_inline_attachments);

    Ok(())
}
