use std::time::Duration;

use service_urls::StaticFileServiceUrl;
use static_file_service_client::StaticFileServiceClient;
use uuid::Uuid;

/// Maximum total raw attachment bytes (existing attachments + inline CID images),
/// matching the upstream 18 MB raw limit before Base64 expansion (~24 MB).
pub const MAX_TOTAL_ATTACHMENT_BYTES: usize = 18_000_000;

const SFS_FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// Validates raw image bytes via magic numbers and returns `(content_type, extension)`.
pub fn detect_image_format(bytes: &[u8]) -> Result<(&'static str, &'static str), String> {
    if bytes.is_empty() {
        return Err("inline image payload is empty".to_string());
    }

    // PNG: 89 50 4E 47 0D 0A 1A 0A
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Ok(("image/png", "png"));
    }

    // JPEG: FF D8 FF
    if bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok(("image/jpeg", "jpg"));
    }

    // GIF: GIF87a or GIF89a
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Ok(("image/gif", "gif"));
    }

    // WebP: RIFF....WEBP
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(("image/webp", "webp"));
    }

    Err("inline image payload is not a supported image format (png/jpeg/gif/webp)".to_string())
}

/// Creates a reusable Static File Service client for fetching inline images.
pub fn build_sfs_client() -> Result<StaticFileServiceClient, String> {
    let internal_api_key = std::env::var("INTERNAL_API_KEY")
        .map_err(|_| "INTERNAL_API_KEY is not configured for inline SFS image fetch".to_string())?;
    let sfs_url = StaticFileServiceUrl::new()
        .map_err(|err| format!("failed to resolve StaticFileServiceUrl: {err}"))?
        .to_string();

    Ok(StaticFileServiceClient::with_timeout(
        internal_api_key,
        sfs_url,
        SFS_FETCH_TIMEOUT,
    ))
}

/// Reads raw image bytes from the internal Static File Service with a strict size bound.
pub async fn fetch_sfs_image_bytes(
    client: &StaticFileServiceClient,
    file_id: Uuid,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let bytes = client
        .read_file_bounded(&file_id.to_string(), max_bytes)
        .await
        .map_err(|err| format!("failed to fetch SFS image {file_id}: {err}"))?;

    Ok(bytes.to_vec())
}
