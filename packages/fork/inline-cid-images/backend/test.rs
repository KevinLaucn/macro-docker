use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use email_api_client_core::models::SendRequest;
use email_types::service::address::ContactInfo;
use email_types::service::attachment::AttachmentToSend;
use email_types::service::message::MessageToSend;
use uuid::Uuid;

use super::html::content_id_for_file;
use super::inline_sfs_images_with_fetcher;
use super::sfs::MAX_TOTAL_ATTACHMENT_BYTES;

fn sample_png() -> Vec<u8> {
    // Minimal valid PNG header + IHDR bytes
    vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
    ]
}

fn sample_jpeg() -> Vec<u8> {
    vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F']
}

fn sample_webp() -> Vec<u8> {
    vec![
        b'R', b'I', b'F', b'F', 0x24, 0x00, 0x00, 0x00, b'W', b'E', b'B', b'P', b'V', b'P', b'8',
    ]
}

fn make_message(body_html: Option<String>, attachments: Option<Vec<AttachmentToSend>>) -> MessageToSend {
    MessageToSend {
        db_id: None,
        provider_id: None,
        replying_to_id: None,
        provider_thread_id: None,
        thread_db_id: None,
        link_id: Uuid::new_v4(),
        subject: "Inline CID test".to_string(),
        to: Some(vec![ContactInfo {
            name: Some("Recipient".to_string()),
            email: "recipient@example.com".to_string(),
            photo_url: None,
        }]),
        cc: None,
        bcc: None,
        body_text: Some("Plain fallback".to_string()),
        body_html,
        body_macro: None,
        attachments,
        headers_json: None,
        send_time: None,
    }
}

#[tokio::test]
async fn single_multi_and_duplicate_images_deduplicate_cid_and_preserve_attributes() {
    let id1 = Uuid::new_v4();
    let id2 = Uuid::new_v4();
    let html = format!(
        r#"<p>Hello</p>
        <IMG class="hero" style="max-width:100%" width="300" height="200" alt="First" src="/static-file/file/{id1}">
        <img src='https://mail.selfhost.example/file/{id2}?v=1' alt='Second'>
        <img src="https://mail.selfhost.example/static-file/file/{id1}" alt="Duplicate">"#
    );
    let mut msg = make_message(Some(html), None);

    let store: Arc<HashMap<Uuid, Vec<u8>>> = Arc::new(HashMap::from([
        (id1, sample_png()),
        (id2, sample_jpeg()),
    ]));
    let fetch_count = Arc::new(AtomicUsize::new(0));
    let allowed = vec!["mail.selfhost.example".to_string()];

    let store_ref = store.clone();
    let count_ref = fetch_count.clone();
    inline_sfs_images_with_fetcher(&mut msg, &allowed, move |file_id, _max| {
        let store = store_ref.clone();
        let count = count_ref.clone();
        Box::pin(async move {
            count.fetch_add(1, Ordering::SeqCst);
            store
                .get(&file_id)
                .cloned()
                .ok_or_else(|| format!("missing {file_id}"))
        })
    })
    .await
    .expect("inlining should succeed");

    // Only 2 fetches for 3 <img> tags because id1 is duplicated.
    assert_eq!(fetch_count.load(Ordering::SeqCst), 2);

    let cid1 = content_id_for_file(id1);
    let cid2 = content_id_for_file(id2);
    let rewritten = msg.body_html.as_deref().unwrap();
    assert!(rewritten.contains(&format!(r#"src="cid:{cid1}""#)));
    assert!(rewritten.contains(&format!(r#"src="cid:{cid2}""#)) || rewritten.contains(&format!(r#"src='cid:{cid2}'"#)));
    assert!(rewritten.contains(r#"class="hero""#));
    assert!(rewritten.contains(r#"style="max-width:100%""#));
    assert!(rewritten.contains(r#"width="300""#));
    assert!(rewritten.contains(r#"height="200""#));
    assert!(rewritten.contains(r#"alt="First""#));
    assert!(!rewritten.contains("/static-file/file/"));
    assert!(!rewritten.contains("/file/"));

    let attachments = msg.attachments.as_ref().unwrap();
    assert_eq!(attachments.len(), 2);
    assert_eq!(attachments[0].content_id.as_deref(), Some(cid1.as_str()));
    assert!(attachments[0].is_inline);
    assert_eq!(attachments[0].content_type, "image/png");
    assert_eq!(attachments[1].content_id.as_deref(), Some(cid2.as_str()));
    assert!(attachments[1].is_inline);
    assert_eq!(attachments[1].content_type, "image/jpeg");
}

#[tokio::test]
async fn preserves_tracking_pixels_third_party_and_existing_cid() {
    let tracking_id = Uuid::new_v4();
    let third_party_id = Uuid::new_v4();
    let html = format!(
        r#"<div>
            <img src="https://mail.selfhost.example/opens/tok_abc123" width="1" height="1">
            <img src="https://mail.selfhost.example/email/t/o/{tracking_id}" width="1" height="1">
            <img src="https://cdn.thirdparty.example/static-file/file/{third_party_id}">
            <img src="cid:already-inline@example.com">
            <img src="data:image/png;base64,iVBORw0KGgo=">
        </div>"#
    );
    let mut msg = make_message(Some(html.clone()), None);
    let allowed = vec!["mail.selfhost.example".to_string()];
    let fetch_count = Arc::new(AtomicUsize::new(0));
    let count_ref = fetch_count.clone();

    inline_sfs_images_with_fetcher(&mut msg, &allowed, move |_file_id, _max| {
        let count = count_ref.clone();
        Box::pin(async move {
            count.fetch_add(1, Ordering::SeqCst);
            Err("should never fetch".to_string())
        })
    })
    .await
    .expect("should succeed without fetching");

    assert_eq!(fetch_count.load(Ordering::SeqCst), 0);
    assert_eq!(msg.body_html.as_deref(), Some(html.as_str()));
    assert!(msg.attachments.is_none());
}

#[tokio::test]
async fn is_idempotent_across_repeated_calls() {
    let id = Uuid::new_v4();
    let html = format!(r#"<p><img src="/static-file/file/{id}"></p>"#);
    let mut msg = make_message(Some(html), None);
    let allowed: Vec<String> = vec![];
    let fetch_count = Arc::new(AtomicUsize::new(0));

    for _ in 0..2 {
        let count_ref = fetch_count.clone();
        inline_sfs_images_with_fetcher(&mut msg, &allowed, move |_file_id, _max| {
            let count = count_ref.clone();
            Box::pin(async move {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(sample_webp())
            })
        })
        .await
        .expect("call should succeed");
    }

    assert_eq!(fetch_count.load(Ordering::SeqCst), 1);
    assert_eq!(msg.attachments.as_ref().unwrap().len(), 1);
}

#[tokio::test]
async fn builds_valid_rfc5322_mime_with_regular_and_inline_attachments() {
    let id = Uuid::new_v4();
    let sfs_url = format!("https://mail.selfhost.example/static-file/file/{id}");
    let html = format!(r#"<html><body><p>Hi</p><img src="{sfs_url}" alt="pic"></body></html>"#);
    let regular_attachment = AttachmentToSend {
        content_id: None,
        is_inline: false,
        file_name: "report.pdf".to_string(),
        content_type: "application/pdf".to_string(),
        data: b"%PDF-1.4 fake".to_vec(),
    };
    let mut msg = make_message(Some(html), Some(vec![regular_attachment]));
    let allowed = vec!["mail.selfhost.example".to_string()];

    inline_sfs_images_with_fetcher(&mut msg, &allowed, move |_file_id, _max| {
        Box::pin(async move { Ok(sample_png()) })
    })
    .await
    .expect("inlining should succeed");

    let request = SendRequest {
        message_id: Some("test-inline-cid-1@macro.test".to_string()),
        message: msg,
        from: ContactInfo {
            name: Some("Sender".to_string()),
            email: "sender@example.com".to_string(),
            photo_url: None,
        },
        parent_message_id: None,
        references: None,
    };

    let mime_bytes = request.build_mime().expect("build_mime should succeed");
    let mime = String::from_utf8_lossy(&mime_bytes);
    let cid = content_id_for_file(id);

    assert!(mime.contains(&format!("Content-ID: <{cid}>")), "missing Content-ID header in MIME:\n{mime}");
    assert!(mime.contains("Content-Disposition: inline"), "missing inline Content-Disposition in MIME");
    assert!(mime.contains("Content-Transfer-Encoding: base64"), "missing base64 transfer encoding in MIME");
    assert!(mime.contains("report.pdf"), "regular attachment should be preserved");
    assert!(!mime.contains(&sfs_url), "original SFS URL must not remain in MIME");

    // Verify decoded HTML part (mail-builder may quoted-printable fold long lines).
    let parsed = mailparse::parse_mail(&mime_bytes).expect("valid RFC 5322 MIME");
    fn find_html_body(part: &mailparse::ParsedMail<'_>) -> Option<String> {
        if part.ctype.mimetype.eq_ignore_ascii_case("text/html") {
            return part.get_body().ok();
        }
        for sub in &part.subparts {
            if let Some(found) = find_html_body(sub) {
                return Some(found);
            }
        }
        None
    }
    let decoded_html = find_html_body(&parsed).expect("MIME must contain a text/html part");
    assert!(decoded_html.contains(&format!("cid:{cid}")), "missing cid reference in decoded HTML part: {decoded_html}");
    assert!(!decoded_html.contains(&sfs_url), "original SFS URL must not remain in decoded HTML part");
}

#[tokio::test]
async fn fails_closed_on_sfs_error_invalid_bytes_and_size_limit() {
    let id = Uuid::new_v4();
    let html = format!(r#"<img src="/static-file/file/{id}">"#);

    // 1. SFS read failure
    let mut msg_err = make_message(Some(html.clone()), None);
    let err = inline_sfs_images_with_fetcher(&mut msg_err, &[], |_id, _max| {
        Box::pin(async { Err("SFS 503 unavailable".to_string()) })
    })
    .await
    .unwrap_err();
    assert!(err.contains("SFS 503"));
    assert_eq!(msg_err.body_html.as_deref(), Some(html.as_str()));

    // 2. Non-image bytes
    let mut msg_bad = make_message(Some(html.clone()), None);
    let err = inline_sfs_images_with_fetcher(&mut msg_bad, &[], |_id, _max| {
        Box::pin(async { Ok(b"<html>not an image</html>".to_vec()) })
    })
    .await
    .unwrap_err();
    assert!(err.contains("not a supported image format"));

    // 3. Exceeds 18 MB limit
    let existing = AttachmentToSend {
        content_id: None,
        is_inline: false,
        file_name: "big.bin".to_string(),
        content_type: "application/octet-stream".to_string(),
        data: vec![0u8; MAX_TOTAL_ATTACHMENT_BYTES - 4],
    };
    let mut msg_big = make_message(Some(html), Some(vec![existing]));
    let err = inline_sfs_images_with_fetcher(&mut msg_big, &[], |_id, _max| {
        Box::pin(async { Ok(sample_png()) }) // 12 bytes > remaining 4 bytes
    })
    .await
    .unwrap_err();
    assert!(err.contains("exceeds limit"));
}
