---
title: "fix(fork): restore build artifact ownership and realtime watch paths"
date: 2026-12-08
area: "fork"
crates:
  - "fork-governance"
paths:
  - ".fork/customizations.yml"
  - ".fork/remaining-core-diffs.yml"
severity: ci
source: written
---

# fix(fork): restore build artifact ownership and realtime watch paths

PR not opened; merge date pending.

## Symptom

The post-sync core drift gate rejected two generated build inputs. Mail realtime
dependency watches still referenced directories removed by the upstream move.

## Root cause

The dependency closure and Linux dependency hash were updated without restoring
their exact customization ownership and derived snapshot entries. The realtime
watch list did not follow the email and Soup realtime crate relocations.
Runtime sync configuration and attachment preview key watches also kept old paths.

## Fix

Register the generated inputs under their existing feature owners, regenerate
the drift snapshot, and point realtime, runtime sync and attachment preview
watches at the current paths.

## How it was found

Post-sync gate execution and inspection of dependency watch paths.

## Prevention

The core drift gate verifies exact ownership and snapshot parity. Verify the
updated watch patterns against current mailbox and Soup realtime paths.

## Prior art

Commit `89605e8cf2` registered the dependency hash owner; `eaa7420925` recorded
its snapshot. Commit `8f1ac67ab4` regenerated the worker closure without owning it.
[PR #9556](https://github.com/macro-inc/macro/pull/9556) documents that dependency
changes require matching Nix hashes; reverting the hash would break the build.
