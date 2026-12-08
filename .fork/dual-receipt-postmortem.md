# Dual receipt compatibility

PR not opened; assign its numbered postmortem path when opened.

## Root cause

Scheduled delivery added the official tracking pixel before the fork cleanup,
which removed both legacy and official pixels. Only the fork pixel survived.

## Fix

Run fork cleanup and injection before official tracking. Historical pixels are
still removed; the official service appends the current delivery's pixel last.
Retire the fork tracking after validating the official flow in production.

## Prior art

Commit d415f56813 added official pixel removal to avoid resending historical
tracking in quoted messages. Preserve that cleanup and adjust ordering instead.

## Prevention

Keep the quoted-pixel cleanup regressions and the official receipt service tests.
Production acceptance requires a newly sent test message; existing messages do
not gain an official pixel retroactively.
