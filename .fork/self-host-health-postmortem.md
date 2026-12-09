---
pr: 0
title: "fix(self-host-health): time gmail stalls from observed lag"
date: 2026-12-08
area: "self-host-health"
crates:
  - "authentication_service"
paths:
  - "packages/fork/self-host-health/backend/self_host_health.rs"
  - "packages/fork/self-host-health/backend/self_host_health/probes.rs"
  - "packages/fork/self-host-health/backend/self_host_health/sync_lag.rs"
  - "packages/fork/self-host-health/README.md"
severity: user-facing
source: written
---

# fix(self-host-health): time gmail stalls from observed lag

Local change; no pull request or merge yet. Move this record into `postmortems/`
with the assigned PR number when a pull request is opened.

## Symptom

An idle mailbox could trigger a persistent sync-progress warning immediately
after a new remote change. Reauthorization warnings could also remain cached.

## Root cause

The probe used the local cursor's last database update as the beginning of lag,
including healthy idle time. It also renewed provider watches during diagnostics,
treated mailbox authentication issues as critical, and cached failures for two
minutes.

## Fix

Track continuous remote lead per mailbox, restarting the 20-minute timer on local
progress or interrupted observation. Remove watch renewal from diagnostics, make
mailbox authentication issues warnings, and cache unhealthy results for 30 seconds.

## How it was found

Code inspection of progress classification and the health report cache.

## Prevention

Deterministic state-machine tests cover idle mailboxes, first changes, sustained
stalls, independent links, catch-up, progress, reconnects, observation gaps, and
missing or invalid cursors. Tests advance an injected monotonic timestamp.

## Prior art

- Commit e6773ad8c0 extended the threshold from three to 20 minutes without
  correcting the idle-time assumption.
- Commit 8b53e52321 included warnings in persistent health notifications.
- Upstream PR #7898 preserves the normal reauthorization gate for Gmail sync.
- Upstream PR #13731 documents Gmail quota contention; diagnostics should avoid
  unnecessary provider mutations.
