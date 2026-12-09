//! Self-host notification transport. Keep rendering and delivery policy upstream.

use lettre::message::header::{HeaderName, HeaderValue};
use lettre::message::{Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::extension::ClientId;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use notification_outbound::email::{EmailServiceOps, OutgoingEmail};
use rootcause::Report;
use std::time::Duration;

macro_env_var::maybe_env_vars! {
    struct SmtpHost;
    struct SmtpPort;
    struct SmtpSecurity;
    struct SmtpUsername;
    struct SmtpPassword;
    struct SenderBaseAddress;
    struct MailFrom;
}

pub enum NotificationEmailService {
    Ses(aws_sdk_sesv2::Client),
    Smtp(AsyncSmtpTransport<Tokio1Executor>),
}

impl NotificationEmailService {
    pub fn sender_address(&self, default: &str) -> String {
        match self {
            Self::Ses(_) => default.to_owned(),
            Self::Smtp(_) => MailFrom::new()
                .and_then(|value| value.value().map(str::to_owned))
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| default.to_owned()),
        }
    }

    pub fn from_env(ses: aws_sdk_sesv2::Client) -> anyhow::Result<Self> {
        let Some(host) = SmtpHost::new().and_then(|value| value.value().map(str::to_owned)) else {
            return Ok(Self::Ses(ses));
        };
        if host.trim().is_empty() {
            return Ok(Self::Ses(ses));
        }
        let port = SmtpPort::new()
            .and_then(|value| value.value().map(str::to_owned))
            .unwrap_or_else(|| "587".to_owned())
            .parse::<u16>()?;
        let security = SmtpSecurity::new()
            .and_then(|value| value.value().map(str::to_owned))
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| match port {
                25 | 1025 => "NONE".to_owned(),
                465 => "SSL".to_owned(),
                _ => "TLS".to_owned(),
            });
        let mut builder = match security.to_ascii_uppercase().as_str() {
            "TLS" => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)?,
            "SSL" => AsyncSmtpTransport::<Tokio1Executor>::relay(&host)?,
            "NONE" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host),
            _ => anyhow::bail!("SMTP_SECURITY must be TLS, SSL or NONE"),
        }
        .port(port)
        .timeout(Some(Duration::from_secs(10)));

        if let Some(domain) = SenderBaseAddress::new()
            .and_then(|value| value.value().map(str::to_owned))
            .filter(|value| !value.trim().is_empty())
        {
            builder = builder.hello_name(ClientId::Domain(domain));
        }

        // IP-based relays must not receive AUTH with empty credentials.
        if let Some(username) =
            SmtpUsername::new().and_then(|value| value.value().map(str::to_owned))
            && !username.is_empty()
        {
            let password = SmtpPassword::new()
                .and_then(|value| value.value().map(str::to_owned))
                .filter(|value| !value.is_empty())
                .ok_or_else(|| anyhow::anyhow!("SMTP_PASSWORD is required with SMTP_USERNAME"))?;
            if security.eq_ignore_ascii_case("NONE") {
                anyhow::bail!("SMTP authentication requires TLS or SSL");
            }
            builder = builder.credentials(Credentials::new(username, password));
        }
        tracing::info!(
            transport = "smtp",
            "notification email transport configured"
        );
        Ok(Self::Smtp(builder.build()))
    }
}

fn smtp_message(email: &OutgoingEmail<'_>) -> Result<Message, Report> {
    if email.from.chars().any(char::is_control) {
        return Err(rootcause::report!("invalid notification From address"));
    }
    let mut builder = Message::builder()
        .from(
            email
                .from
                .parse::<Mailbox>()
                .map_err(|_| rootcause::report!("invalid notification From address"))?,
        )
        .to(email
            .to
            .parse::<Mailbox>()
            .map_err(|_| rootcause::report!("invalid notification recipient"))?)
        .subject(email.subject);
    // Upstream already RFC 2047-encodes display names. Re-encoding them as a
    // quoted mailbox name would display the encoded words literally. Preserve
    // only parsed, printable ASCII headers; never permit folding or injection.
    if email.from.is_ascii() {
        builder = builder.raw_header(HeaderValue::dangerous_new_pre_encoded(
            HeaderName::new_from_ascii_str("From"),
            email.from.clone(),
            email.from.clone(),
        ));
    }
    if let Some(reply_to) = email.reply_to {
        builder = builder.reply_to(
            reply_to
                .parse::<Mailbox>()
                .map_err(|_| rootcause::report!("invalid notification Reply-To address"))?,
        );
    }
    match email.text_body {
        Some(text) => builder.multipart(
            MultiPart::alternative()
                .singlepart(SinglePart::plain(text.to_owned()))
                .singlepart(SinglePart::html(email.html_body.to_owned())),
        ),
        None => builder.singlepart(SinglePart::html(email.html_body.to_owned())),
    }
    .map_err(|_| rootcause::report!("could not construct notification SMTP message"))
}

impl EmailServiceOps for NotificationEmailService {
    async fn send_email(&self, email: &OutgoingEmail<'_>) -> Result<(), Report> {
        match self {
            Self::Ses(client) => EmailServiceOps::send_email(client, email).await,
            Self::Smtp(client) => {
                let message = smtp_message(email)?;
                client
                    .send(message)
                    .await
                    .map_err(|error| rootcause::report!("SMTP send failed: {error}"))?;
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smtp_preserves_sender_reply_to_and_both_signed_body_alternatives() {
        let email = OutgoingEmail {
            from: "\"Sender (via Macro)\" <sender@example.com>".to_owned(),
            to: "recipient@example.com",
            reply_to: Some("reply@example.com"),
            subject: "A notification",
            html_body: "<p>Notification</p><a href=\"https://example.com/unsubscribe?signed=1\">unsubscribe</a>",
            text_body: Some("Notification"),
            tracking: None,
        };
        let message = smtp_message(&email).expect("valid notification");
        let raw = String::from_utf8(message.formatted()).expect("UTF-8 message");
        assert!(raw.contains("From: \"Sender (via Macro)\" <sender@example.com>"));
        assert!(raw.contains("Reply-To: reply@example.com"));
        assert!(raw.contains("multipart/alternative"));
        assert!(raw.contains("text/plain"));
        assert!(raw.contains("text/html"));
        assert!(raw.contains("signed=3D1"));
        assert_eq!(message.envelope().to().len(), 1);
        assert_eq!(
            message.envelope().to()[0].to_string(),
            "recipient@example.com"
        );
    }

    #[test]
    fn invalid_recipient_cannot_be_reported_as_delivered() {
        let email = OutgoingEmail {
            from: "sender@example.com".to_owned(),
            to: "invalid recipient",
            reply_to: None,
            subject: "A notification",
            html_body: "<p>Notification</p>",
            text_body: None,
            tracking: None,
        };
        assert!(smtp_message(&email).is_err());
    }

    #[test]
    fn encoded_sender_names_are_preserved_and_header_injection_is_rejected() {
        let mut email = OutgoingEmail {
            from: "=?UTF-8?Q?=E5=BC=A0=E4=B8=89_=28via_Macro=29?= <sender@example.com>".to_owned(),
            to: "recipient@example.com",
            reply_to: None,
            subject: "A notification",
            html_body: "<p>Notification</p>",
            text_body: None,
            tracking: None,
        };
        let raw = String::from_utf8(smtp_message(&email).expect("encoded From").formatted())
            .expect("UTF-8 message");
        assert!(raw.contains(&format!("From: {}\r\n", email.from)));
        email.from = "sender@example.com\r\nBcc: other@example.com".to_owned();
        assert!(smtp_message(&email).is_err());
    }

    #[tokio::test]
    async fn relay_rejection_is_returned_to_the_existing_queue_retry_policy() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("SMTP listener");
        let port = listener.local_addr().expect("listener address").port();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.expect("SMTP connection");
            let (read, mut write) = socket.into_split();
            let mut read = BufReader::new(read);
            write
                .write_all(b"220 localhost SMTP\r\n")
                .await
                .expect("greeting");
            loop {
                let mut line = String::new();
                if read.read_line(&mut line).await.expect("SMTP command") == 0 {
                    break;
                }
                if line.starts_with("EHLO") {
                    write
                        .write_all(b"250 localhost\r\n")
                        .await
                        .expect("EHLO response");
                } else if line.starts_with("MAIL FROM:") {
                    write
                        .write_all(b"250 sender accepted\r\n")
                        .await
                        .expect("sender response");
                } else if line.starts_with("RCPT TO:") {
                    write
                        .write_all(b"550 recipient rejected\r\n")
                        .await
                        .expect("recipient response");
                    break;
                } else {
                    panic!("unexpected SMTP command");
                }
            }
        });
        let transport = NotificationEmailService::Smtp(
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1")
                .port(port)
                .build(),
        );
        let email = OutgoingEmail {
            from: "sender@example.com".to_owned(),
            to: "recipient@example.com",
            reply_to: None,
            subject: "A notification",
            html_body: "<p>Notification</p>",
            text_body: None,
            tracking: None,
        };
        assert!(transport.send_email(&email).await.is_err());
        server.await.expect("SMTP server completed");
    }
}
