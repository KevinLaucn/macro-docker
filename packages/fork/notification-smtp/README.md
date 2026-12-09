# Notification SMTP

The notification service selects SMTP when `SMTP_HOST` is nonempty; without it,
the upstream SES transport stays active. The existing notification renderer,
signed unsubscribe links, queue acknowledgements and retry policy remain upstream.

`SMTP_PORT` defaults to 587. `SMTP_SECURITY` accepts TLS (STARTTLS), SSL
(implicit TLS), or NONE. When omitted, ports 25 and 1025 select NONE, 465 selects
SSL, and other ports select TLS. The EHLO identity uses
`SENDER_BASE_ADDRESS`. SMTP uses `MAIL_FROM` when set, otherwise the upstream
address derived from `SENDER_BASE_ADDRESS` and `ENVIRONMENT`. SES retains its
upstream address selection.

Leave both `SMTP_USERNAME` and `SMTP_PASSWORD` empty for an IP-authorized relay.
Authentication requires TLS or SSL. SMTP errors are returned to the upstream
worker; no message is acknowledged merely because it was handed to this adapter.

Keep relay IP allowlists aligned with Docker's actual outbound address family.
For example, authorizing only the host's IPv4 address does not authorize IPv6.
No SMTP message body, recipient or credentials are logged by this adapter.

Retire the composition hook when upstream notification mail supports these SMTP
settings and preserves From, Reply-To and both MIME alternatives.
