//! Private feature modules for email_service.

// PRIVATE-HOOK: read_receipts:module
#[path = "../../../../packages/fork/read-receipts/backend/service/mod.rs"]
pub mod read_receipts;

// PRIVATE-HOOK: inline_cid_images:module
#[path = "../../../../packages/fork/inline-cid-images/backend/repair.rs"]
pub mod inline_cid_images;
