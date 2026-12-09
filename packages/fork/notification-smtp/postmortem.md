# fix(notifications): deliver self-host mail through configured smtp

Draft for the eventual fix PR; move to postmortems with its assigned PR number.

## Symptom

Notification emails repeatedly failed and their SQS receipt histories increased
the size and CPU cost of LocalStack persistence.

## Root cause

Self-host configuration supplied SMTP settings, but notification composition
constructed a raw SESv2 client. Local AWS routing sent mail to an unsupported
LocalStack SESv2 endpoint instead of the configured SMTP relay.

## Fix

Select an isolated SMTP adapter at notification composition when SMTP_HOST is set.
Preserve the upstream SES path, MIME content, sender identity, signed unsubscribe
links and delivery acknowledgement policy. Include the adapter in pruned builds.

## How it was found

Correlated persistence CPU peaks with oversized receipt histories and repeated
SESv2 501 failures, then compared notification wiring with the SMTP configuration.

## Prevention

Tests verify MIME preservation, invalid recipients and SMTP rejection propagation.
Production verification checks relay acceptance and successful queue deletion.

## Prior art

- Upstream #10914 removes AI projection producers and consumers and explicitly
  requires purging and dropping their retired queue after deployment.
- Existing ses_client SMTP transport serves a plaintext local sink; notification
  composition bypassed it and production requires TLS and optional authentication.
- Existing self-host relay configuration omits authentication for IP-based relays.
