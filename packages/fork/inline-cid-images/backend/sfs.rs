use std::time::Duration;

use service_urls::StaticFileServiceUrl;
use static_file_service_client::StaticFileServiceClient;
use uuid::Uuid;

/// Maximum total raw attachment bytes (existing attachments + inline CID images),
/// matching the upstream 18 MB raw limit before Base64 expansion (~24 MB).
pub const MAX_TOTAL_ATTACHMENT_BYTES: usize = 18_000_000;

const SFS_FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// Reusable client bundle for resolving SFS presigned URLs and streaming bytes.
#[derive(Clone)]
pub struct SfsImageFetcher {
    sfs_client: StaticFileServiceClient,
    http_client: reqwest::Client,
}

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

/// Creates a reusable Static File Service fetcher for inline images.
pub fn build_sfs_client() -> Result<SfsImageFetcher, String> {
    let internal_api_key = std::env::var("INTERNAL_API_KEY")
        .map_err(|_| "INTERNAL_API_KEY is not configured for inline SFS image fetch".to_string())?;
    let sfs_url = StaticFileServiceUrl::new()
        .map_err(|err| format!("failed to resolve StaticFileServiceUrl: {err}"))?
        .to_string();

    let sfs_client = StaticFileServiceClient::with_timeout(
        internal_api_key,
        sfs_url,
        SFS_FETCH_TIMEOUT,
    );
    let http_client = reqwest::Client::builder()
        .timeout(SFS_FETCH_TIMEOUT)
        .build()
        .map_err(|err| format!("failed to build HTTP client for inline SFS fetch: {err}"))?;

    Ok(SfsImageFetcher {
        sfs_client,
        http_client,
    })
}

/// Reads raw image bytes from the internal Static File Service via its internal
/// presigned URL endpoint, enforcing a strict byte-size bound.
pub async fn fetch_sfs_image_bytes(
    fetcher: &SfsImageFetcher,
    file_id: Uuid,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let presigned_url = fetcher
        .sfs_client
        .get_presigned_url(&file_id.to_string())
        .await
        .map_err(|err| format!("failed to get presigned URL for SFS image {file_id}: {err}"))?;

    let mut response = fetcher
        .http_client
        .get(presigned_url.trim())
        .send()
        .await
        .map_err(|err| format!("failed to download SFS image {file_id}: {err}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "failed to download SFS image {file_id}: HTTP {status}"
        ));
    }

    if response
        .content_length()
        .is_some_and(|len| len > max_bytes as u64)
    {
        return Err(format!(
            "SFS image {file_id} exceeds maximum allowed size of {max_bytes} bytes"
        ));
    }

    let mut buf = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| format!("failed reading SFS image {file_id} stream: {err}"))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(format!(
                "SFS image {file_id} exceeds maximum allowed size of {max_bytes} bytes"
            ));
        }
        buf.extend_from_slice(&chunk);
    }

    Ok(buf)
}
