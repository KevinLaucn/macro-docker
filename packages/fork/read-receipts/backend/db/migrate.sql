-- Run by migrate.py: each invocation commits at most one bounded page.
BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '15s';
WITH batch AS MATERIALIZED (
    SELECT id, to_jsonb(m) AS legacy
    FROM email_messages m
    WHERE id > :'cursor'::uuid
    ORDER BY id
    LIMIT :batch_size
), migrated AS (
    INSERT INTO email_message_read_receipts
        (message_id, token, open_count, first_opened_at, last_opened_at)
    SELECT id,
           translate(rtrim(encode(gen_random_bytes(32), 'base64'), '='), '+/', '-_'),
           GREATEST(COALESCE((legacy->>'open_count')::integer, 0), 0),
           (legacy->>'first_opened_at')::timestamptz,
           (legacy->>'last_opened_at')::timestamptz
    FROM batch
    WHERE legacy->>'open_tracking_token' IS NOT NULL
      AND (legacy->>'is_sent')::boolean AND NOT (legacy->>'is_draft')::boolean
    ON CONFLICT (message_id) DO UPDATE SET
        open_count = GREATEST(email_message_read_receipts.open_count, EXCLUDED.open_count),
        first_opened_at = LEAST(email_message_read_receipts.first_opened_at, EXCLUDED.first_opened_at),
        last_opened_at = GREATEST(email_message_read_receipts.last_opened_at, EXCLUDED.last_opened_at)
    WHERE (email_message_read_receipts.open_count,
           email_message_read_receipts.first_opened_at,
           email_message_read_receipts.last_opened_at) IS DISTINCT FROM
          (GREATEST(email_message_read_receipts.open_count, EXCLUDED.open_count),
           LEAST(email_message_read_receipts.first_opened_at, EXCLUDED.first_opened_at),
           GREATEST(email_message_read_receipts.last_opened_at, EXCLUDED.last_opened_at))
    RETURNING message_id
)
SELECT (SELECT id::text FROM batch ORDER BY id DESC LIMIT 1),
       (SELECT count(*) FROM batch), (SELECT count(*) FROM migrated);
COMMIT;
