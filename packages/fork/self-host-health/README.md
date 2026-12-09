# Self-host health diagnostics

The admin health endpoint observes infrastructure and mailbox state. It does not
renew Gmail watches, advance synchronization cursors, or clear reauthorization
flags; those remain the responsibility of the normal mailbox lifecycle.

Gmail progress checks compare numeric remote and local history IDs. A mailbox
that is idle, caught up, or has not initialized its local cursor does not raise a
progress warning. A newly observed remote lead appears as progress under
observation, without a warning or persistent toast. A warning requires 20 minutes
of observed remote lead with no change to the local cursor. Any local progress
restarts that timer, even if more remote changes remain.

Observations are isolated by admin user and mailbox link. Catch-up, disabled
sync, reauthorization, provider errors, missing or invalid cursors, and removal of
a link clear its observation. A gap exceeding five minutes between successful
observations restarts the timer. State is process-local and is reset on service
restart; this is an interactive diagnostic, not a continuous monitoring service.

Successful Gmail results are cached for 120 seconds; warning and error results
for 30 seconds. The enclosing health report is cached for 30 seconds, and the
frontend polls every minute. Recovery is reflected after these caches expire;
the existing recheck button refreshes the query but does not bypass server caches.
Mailbox authorization issues are warnings rather than system-wide critical
failures. Existing persistent-toast rules still apply to confirmed warnings.

The pure observation state machine is covered by Rust unit tests in
`backend/self_host_health/sync_lag.rs`, included in authentication-service tests.
