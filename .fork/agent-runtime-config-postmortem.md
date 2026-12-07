---
title: "fix(self-host): provision required agent runtime configuration"
date: 2026-12-08
area: "self-host"
severity: user-facing
source: written
---

# Required agent runtime configuration

PR not opened; move this record to its numbered postmortem path when opened.

## Symptom

The updated agent harness restarted because its required operator credential
and runtime bundle bucket were absent from the self-host environment.

## Root cause

Upstream added two required configuration fields. The standalone environment
template and credential generator did not follow them, while the runtime watch
list omitted the service's configuration source. Static release checks accepted
the incomplete template.

## Fix

Add the dedicated random operator credential and the native local runtime bucket
to the template. Preserve the credential during backfill, reject templates
missing either field, and watch the upstream configuration files.

## How it was found

Post-update container health verification and configuration error logs.

## Prevention

Standalone release tests remove each required field and verify rejection. A
generator test verifies missing-key backfill, credential independence, and
preservation on a subsequent invocation. Existing credentials are not rotated.

## Prior art

The native local environment generator already supplies a dedicated operator key
and the resource catalog declares the runtime bucket. PR #14152 documents the
operator key's environment-specific scope; it must not reuse service auth.
