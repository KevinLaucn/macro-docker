# Inline CID Images (`packages/fork/inline-cid-images`)

Private fork module that rewrites whitelisted Static File Service (SFS) `<img>` references in outbound HTML emails into RFC 2392 `cid:` inline MIME attachments (`Content-Disposition: inline`, `Content-ID: <sfs-<uuid>@macro.inline>`).

## Architecture

- `backend/html.rs`: HTML `<img>` scanner and rewriter built on `lol_html`. Preserves all original attributes (`style`, `width`, `height`, `alt`, `class`, etc.) and deduplicates repeated references to the same SFS `file_id` so the image payload is embedded once.
- `backend/sfs.rs`: Authorized internal SFS byte reader (`StaticFileServiceClient::read_file_bounded`), image magic-byte validation (`image/png`, `image/jpeg`, `image/gif`, `image/webp`), and total attachment size budget enforcement (`18_000_000` raw bytes).
- `backend/mod.rs`: Entrypoint `inline_sfs_images_for_send` and testable core `inline_sfs_images_with_fetcher`.
- `backend/test.rs`: Unit tests covering deduplication, tracking pixel preservation, SSRF/third-party exclusion, idempotency, failure modes, and real RFC 5322 MIME verification via `SendRequest::build_mime()`.

## Security Boundaries

1. **No arbitrary URL fetching (SSRF prevention)**: Only relative SFS paths (`/static-file/file/<uuid>`, `/file/<uuid>`) or URLs whose host explicitly matches configured environment origins (`SFS_PUBLIC_URL`, `WEB_APP_URL`, `EMAIL_SERVICE_PUBLIC_URL`, `SFS_URL`) are eligible. Third-party URLs are left untouched.
2. **Magic-byte verification**: Downloaded bytes are validated against PNG, JPEG, GIF, and WebP signatures. Empty or non-image payloads fail closed.
3. **Fail-closed delivery**: SFS read errors, invalid image payloads, or attachment size limit violations return `Err(...)` to block delivery rather than silently falling back to external SFS links.
4. **Tracking pixel protection**: Any URL containing `/t/o/`, `/email/t/o/`, `/opens/`, or `/email/opens/` is explicitly excluded, and the hook runs before `attach_open_tracking_pixel` and `read_receipts.tracked_html`.

## Upstream Retirement

If upstream Macro implements native CID inline image embedding in `email_service`:

1. Remove the two `PRIVATE-HOOK: inline_cid_images:*` hooks in `services/email_service/src/util/gmail/send.rs` and `services/email_service/src/outbound/scheduled_delivery.rs`.
2. Remove `inlineCidImagesBackendSrc` wiring from `nix/cloud-storage.nix`.
3. Remove `packages/fork/inline-cid-images/`.
