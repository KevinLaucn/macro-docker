-- Maps secondary provider thread/conversation IDs (e.g. when a reply subject
-- change causes Gmail or Outlook to mint a new provider thread) back to the
-- original Macro email_threads.id within the same mailbox (link_id).
CREATE TABLE IF NOT EXISTS email_thread_provider_aliases (
    link_id UUID NOT NULL REFERENCES email_links(id) ON DELETE CASCADE,
    provider_thread_id TEXT NOT NULL,
    thread_id UUID NOT NULL REFERENCES email_threads(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (link_id, provider_thread_id)
);

CREATE INDEX IF NOT EXISTS idx_email_thread_provider_aliases_thread_id
    ON email_thread_provider_aliases (thread_id);
