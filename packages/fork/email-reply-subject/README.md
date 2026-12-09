# Email Reply Subject (`EMAIL-REPLY-SUBJECT-001`)

Isolated fork feature for editing the email `Subject` when replying.

## Module & Hook Points

- **Fork module**: `packages/fork/email-reply-subject/`
  - `replySubjectState.ts`: feature state, modification detection, auto-expand on draft restore
  - `ReplySubjectButton.tsx`: "Subject" trigger button after Bcc
  - `ReplySubjectRow.tsx`: desktop & mobile subject input row
- **Feature flag**: `enableEmailReplySubject` in `apps/web/src/lib/core/constant/featureFlags.ts`
  - PostHog key: `enable-email-reply-subject`
  - Env override: `VITE_ENABLE_EMAIL_REPLY_SUBJECT=true` (or `window.__MACRO_ENV__.ENABLE_EMAIL_REPLY_SUBJECT = true`)
  - Default: `false` (off)
- **Hook points**:
  - `apps/web/src/features/email-compose/views/reply-input.tsx`: initializes `createReplySubjectState`, passes `isSubjectModified` to `createReplyComposer`, wires `replySubject` to `ReplyEnvelope`.
  - `apps/web/src/features/email-compose/views/reply-envelope.tsx`: renders `ReplySubjectButton` after `Bcc` and `ReplySubjectRow` below recipients.
  - `apps/web/src/features/email-compose/primitives/reply-composer.ts` & `prepare-email-body.ts`: allows saving a draft when only the reply subject was modified.

## Database Changes

- Migration: `crates/macro_db/macro_db_client/migrations/20261208152400_email_thread_provider_aliases.sql`
  - Adds `email_thread_provider_aliases (link_id, provider_thread_id, thread_id, created_at)` with `PRIMARY KEY (link_id, provider_thread_id)` and `ON DELETE CASCADE` on both `email_links(id)` and `email_threads(id)`.
  - Preserves `email_threads.provider_id` untouched; never merges across different mailboxes (`link_id`).

## Backend Hook Points

- `crates/email/email_db_client/src/threads/provider_identity.rs`, `get.rs`, `insert.rs`: resolve canonical threads via `email_thread_provider_aliases` and same-mailbox `In-Reply-To`/`References` headers; record aliases when sending or syncing a split provider thread.
- `crates/email/email/outbound/src/mailbox_pg/ingest.rs`, `drafts.rs`, `scheduled_delivery_pg.rs`: resolve and persist provider thread aliases during sync and send confirmation.
- `crates/email/email_db_client/src/messages/scheduled/delivery.rs` & `services/email_service/src/outbound/scheduled_delivery.rs`: omit mismatched old Gmail `threadId` when normalized subject changes while keeping `In-Reply-To` and `References`.
- `apps/web/src/lib/queries/email/graphql/optimistic-thread.ts`, `crates/email/email/outbound/src/email_pg_repo/thread.rs`, `dynamic/query.rs`: ensure saving a reply draft does not overwrite the thread's list preview title before sending.

## Disabling vs. Complete Removal

- **Disable (safe, zero data loss)**:
  - Turn off `enable-email-reply-subject` in PostHog or unset `VITE_ENABLE_EMAIL_REPLY_SUBJECT` / `ENABLE_EMAIL_REPLY_SUBJECT`.
  - Existing emails, drafts (including drafts with modified subjects), aliased threads, and conversation history remain readable and replyable.
- **Complete removal**:
  1. Remove the `PRIVATE-HOOK: email_reply_subject:*` blocks in frontend (`reply-input.tsx`, `reply-envelope.tsx`, `reply-composer.ts`, `prepare-email-body.ts`, `optimistic-thread.ts`, `featureFlags.ts`) and backend (`provider_identity.rs`, `get.rs`, `insert.rs`, `ingest.rs`, `drafts.rs`, `scheduled_delivery_pg.rs`, `delivery.rs`, `scheduled_delivery.rs`, `thread.rs`, `dynamic/query.rs`).
  2. Delete `packages/fork/email-reply-subject/`.
  3. Remove `EMAIL-REPLY-SUBJECT-001` from `.fork/customizations.yml` and its hooks from `.fork/private-hooks.yml`.
  4. Do **not** delete `email_messages`, `email_threads`, or `email_thread_provider_aliases` data so previously linked emails remain grouped and accessible.
