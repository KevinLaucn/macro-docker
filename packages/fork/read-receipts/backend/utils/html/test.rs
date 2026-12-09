use super::*;

const BASE_URL: &str = "https://email-service.macro.com";
const TOKEN: &str = "open-tracking-token-test";

#[test]
fn strip_removes_own_pixels_only() {
    let url = format!("{BASE_URL}/t/o/{TOKEN}");
    let html = format!(
        r#"<p>hi</p><img src="{url}" alt="" width="1" height="1"><img src="https://example.com/logo.png">"#
    );

    let stripped = strip_open_tracking_pixels(&html, BASE_URL);

    assert!(!stripped.contains("/t/o/"));
    assert!(stripped.contains("https://example.com/logo.png"));
    assert!(stripped.contains("<p>hi</p>"));
}

#[test]
fn strip_removes_cross_environment_pixels() {
    let html = format!(
        r#"<blockquote><img src="https://email-service-dev.macro.com/t/o/{TOKEN}" width="1" height="1"></blockquote>"#
    );

    let stripped = strip_open_tracking_pixels(&html, BASE_URL);

    assert!(!stripped.contains("/t/o/"));
    assert!(stripped.contains("<blockquote>"));
}

#[test]
fn strip_keeps_lookalike_third_party_pixels() {
    let html = r#"<img src="https://tracker.example.com/t/o/abc" width="1" height="1">"#;

    let stripped = strip_open_tracking_pixels(html, BASE_URL);

    assert_eq!(stripped, html);
}

#[test]
fn strip_open_tracking_pixels_removes_upstream_opens_pixel() {
    let upstream_pixel = format!(
        r#"<img src="{BASE_URL}/opens/01931a2b-c3d4-7e8f-9012-3456789abcde" width="1" height="1">"#
    );
    let html = format!(r#"<html><body><p>upstream message</p>{upstream_pixel}</body></html>"#);

    let cleaned = strip_open_tracking_pixels(&html, BASE_URL);
    assert!(!cleaned.contains("/opens/"));
    assert_eq!(cleaned, "<html><body><p>upstream message</p></body></html>");
}

#[test]
fn strips_both_historical_pixel_formats() {
    let upstream_pixel =
        format!(r#"<img src="{BASE_URL}/opens/upstream-token-12345" width="1" height="1">"#);
    let old_fork_pixel = format!("{BASE_URL}/t/o/fork-token-67890");
    let html = format!(r#"<div><p>quoted</p><img src="{old_fork_pixel}">{upstream_pixel}</div>"#);

    let cleaned = strip_open_tracking_pixels(&html, BASE_URL);
    assert!(!cleaned.contains("/opens/"));
    assert!(!cleaned.contains("fork-token-67890"));

    assert_eq!(cleaned, "<div><p>quoted</p></div>");
}

#[test]
fn strip_blocked_pixels_removes_1x1_and_preserves_cid_and_regular_images() {
    let html = r#"
        <p>Hello world</p>
        <img src="https://tracker.com/pixel.gif" width="1" height="1" alt="">
        <img src="https://tracker.com/pixel2.gif" style="width: 1px; height: 1px;">
        <img src="https://macro.com/t/o/some-token">
        <img src="cid:image001.png@01D" width="1" height="1">
        <img src="https://cdn.example.com/logo.png" width="200" height="50">
    "#;

    let cleaned = strip_blocked_tracking_pixels(html);

    assert!(!cleaned.contains("pixel.gif"));
    assert!(!cleaned.contains("pixel2.gif"));
    assert!(!cleaned.contains("/t/o/some-token"));
    assert!(cleaned.contains("cid:image001.png@01D"));
    assert!(cleaned.contains("logo.png"));
    assert!(cleaned.contains("<p>Hello world</p>"));
}

#[test]
fn strip_blocked_pixels_keeps_third_party_non_pixel_with_tracking_path() {
    let html = r#"<p>Article</p><img src="https://cdn.example.com/t/o/banner.jpg" width="600" height="200">"#;
    let cleaned = strip_blocked_tracking_pixels(html);
    assert_eq!(cleaned, html);
}

#[test]
fn strip_blocked_pixels_removes_self_hosted_uuid_tracking_pixel() {
    let html = r#"<p>Notice</p><img src="https://email.custom-domain.com/t/o/12345678-1234-1234-1234-123456789abc">"#;
    let cleaned = strip_blocked_tracking_pixels(html);
    assert!(!cleaned.contains("12345678-1234-1234-1234-123456789abc"));
    assert_eq!(cleaned, "<p>Notice</p>");
}

#[test]
fn strip_open_tracking_pixels_handles_self_hosted_cross_origin() {
    let self_host_url = "https://email.custom-domain.com";
    let token = "fedcba98-7654-3210-fedc-ba9876543210";
    let pixel_url = open_tracking_pixel_url(self_host_url, token);
    let html = format!(r#"<blockquote><img src="{pixel_url}"></blockquote>"#);

    let cleaned = strip_open_tracking_pixels(&html, self_host_url);
    assert!(!cleaned.contains(token));
    assert_eq!(cleaned, "<blockquote></blockquote>");
}
