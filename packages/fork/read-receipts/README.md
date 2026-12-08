# Official read receipts

The upstream `ReadReceiptService` owns pixel injection, tokens, settings and
counts. This package only adds live UI notifications, batched projections for
the Sent list, the same upstream badge on collapsed messages, and historical
pixel stripping. `/opens/*` is forwarded to the email service. The old `/t/o/*`
endpoint and counter are retired; opens of old emails are intentionally ignored.

After deploying the service cutover, copy historical records with:

```sh
# Set this to the approved target; the tool never uses an ambient DATABASE_URL.
export READ_RECEIPTS_DATABASE_URL='<approved database connection>'
python3 packages/fork/read-receipts/migrate.py --apply
```

This is a data backfill, not a schema migration: no columns or tables are dropped.
It commits at most 500 messages per transaction with lock and statement timeouts.
On interruption, rerun from the start or use the last printed `--after` cursor.
Reruns keep official tokens, take the greater count, earliest first-open and
latest last-open; counts are never summed because the two pixels can represent
the same reading. Drafts and unsent messages are excluded. Existing columns
stay for rollback. Run only after old counter writers have stopped; old emails
receive no further tracking after cutover. The upstream per-inbox tracking
setting replaces the retired global extension switch.

Delivery confirmation refreshes official receipts without remounting the thread.
Queue acceptance never fabricates sent/open state. Counted official opens notify
the inbox's owner and delegates over the existing websocket; a short polling
fallback handles a missed notification. Expanded and collapsed rows render one
badge, and Sent-list highlighting reads the same official counters.

Validation used an isolated PostgreSQL 18.4 database with 1.1 million messages
and receipts (100,000 messages in the largest mailbox plus ten background
mailboxes). Custom and generic plans used the token/primary/thread indexes:
open notification 0.046–0.119 ms, message batch 0.011–0.017 ms, latest-thread
projection 0.234–0.306 ms. A 500-message backfill page took 29.216 ms and read
at most 500 message rows. This seed is below upstream's fleet-wide 100-million
message tier; no production database was queried. The regression also verifies
repeat backfills, existing official tokens, draft exclusion and inbox isolation.

Prior art: `950d7d3b75` separates queue acceptance from delivery and protects
sender pixels; `d415f56813` establishes cleanup-before-injection ordering.
Upstream #8794 confirms that delivery timestamps and the existing thread
refresh must remain authoritative.
