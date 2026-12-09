# Official read receipts: mandatory merge contract

Owner: `READ-RECEIPTS-001`. Load for tracking, send/reply, email rendering,
thread data, receipt queries, websocket dispatch and self-host routes.

The upstream `ReadReceiptService` is the only tracking writer. New sends carry
one `/opens/` pixel; `/t/o/` injection, recording and requests are retired.
The fork package owns only quoted-pixel cleanup, live UI notifications,
Sent-list batch projections, a shared official badge and historical backfill.

Verify this chain:

`queue acceptance → receipt invalidation → authoritative delivered message
→ receipt refresh → official badge (expanded and collapsed) → /opens/ request
→ official record_open counted=true → websocket → official thread snapshot
and matching Sent-list status`.

Never infer delivery from HTTP success, sender identity or an open event.
Queued, failed, cancelled, scheduled and draft messages show no sent receipt.
An older reply's open must not mark a newer reply opened. An early open must
survive queue completion and a stale in-flight snapshot. Missed events have
a polling fallback; a full-page refresh must not be required.

Strip both historical pixel formats from quoted reply/forward HTML before
official injection. Never run cleanup after injection. Sender copies, self-CC,
aliases, shared-only and unknown inbox ownership must not load our pixels.
Only an authorized recipient copy may retain its current official pixel.

The restartable `packages/fork/read-receipts/migrate.py` copies historical
facts into the official table after legacy writers stop. It preserves tokens,
uses maximum count (not a sum), earliest first-open and latest last-open,
excludes drafts/unsent messages, and commits bounded pages with timeouts.
Do not drop old columns during cutover. Production backfill needs explicit
production authorization; coding authorization alone does not grant it.

Watch upstream service/repository, delivery materializers, frontend query keys,
delivery refresh, mapper/schema, renderer, websocket and deployment routes.
Run `just fork-gate` and `bun run --cwd packages/fork/read-receipts test`.
Receipt regressions must exercise real query-cache state, delivery gates,
reordered events, mapper/renderer/composer integration and idempotent backfill.

Browser acceptance: confirm delivery shows Not opened without reload; a counted
open changes the same badge in expanded/collapsed rows and the Sent-list
envelope. A new reply starts unopened. Viewing Sent or preparing replies must
never request our pixels. Do not send real test email without an authorized
mailbox; report real-mail acceptance as blocked if one is unavailable.
