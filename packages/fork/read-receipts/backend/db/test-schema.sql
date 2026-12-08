DROP SCHEMA public CASCADE;
CREATE SCHEMA public;
CREATE EXTENSION pgcrypto;
CREATE TABLE email_links (id uuid PRIMARY KEY, macro_id text NOT NULL);
CREATE TABLE macro_user_links (link_id uuid NOT NULL, primary_macro_id text NOT NULL);
CREATE INDEX ON macro_user_links(link_id);
CREATE TABLE email_messages (
    id uuid PRIMARY KEY, thread_id uuid NOT NULL, link_id uuid NOT NULL,
    is_sent boolean NOT NULL DEFAULT false, is_draft boolean NOT NULL DEFAULT false,
    internal_date_ts timestamptz, sent_at timestamptz, created_at timestamptz NOT NULL DEFAULT now(),
    open_tracking_token uuid, open_count integer NOT NULL DEFAULT 0,
    first_opened_at timestamptz, last_opened_at timestamptz
);
CREATE INDEX ON email_messages(thread_id);
CREATE TABLE email_message_read_receipts (
    message_id uuid PRIMARY KEY REFERENCES email_messages(id) ON DELETE CASCADE,
    token text NOT NULL UNIQUE, open_count integer NOT NULL DEFAULT 0 CHECK(open_count >= 0),
    first_opened_at timestamptz, last_opened_at timestamptz, created_at timestamptz NOT NULL DEFAULT now()
);
