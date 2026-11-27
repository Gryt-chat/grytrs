//! `nodemailer`, for what the service sends: SMTP with STARTTLS where the server offers it (or
//! implicit TLS on 465), a login when both user and password are set, and the mark attached inline.

use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart, header::ContentType};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::config::Smtp;
use crate::digest_mail::MARK_CID;

pub const MARK: &[u8] = include_bytes!("../assets/gryt-mark.png");

pub struct Mailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: String,
    from_name: String,
    reply_to: Option<String>,
}

pub struct Mail<'a> {
    pub to: &'a str,
    pub subject: &'a str,
    pub text: &'a str,
    pub html: &'a str,
}

/// An address with its domain in lower case, as nodemailer writes it.
fn address(a: &str) -> Result<lettre::Address, String> {
    let fixed = match a.rsplit_once('@') {
        Some((user, domain)) => format!("{user}@{}", domain.to_lowercase()),
        None => a.to_string(),
    };
    fixed.parse().map_err(|e| format!("{e}"))
}

impl Mailer {
    pub fn new(smtp: &Smtp) -> Result<Mailer, String> {
        let tls = TlsParameters::new(smtp.host.clone()).map_err(|e| e.to_string())?;
        let mut b = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&smtp.host).port(smtp.port).tls(if smtp.port == 465 { Tls::Wrapper(tls) } else { Tls::Opportunistic(tls) });
        if let (Some(user), Some(pass)) = (&smtp.user, &smtp.pass) {
            b = b.credentials(Credentials::new(user.clone(), pass.clone()));
        }
        Ok(Mailer { transport: b.build(), from: smtp.from.clone(), from_name: smtp.from_name.clone(), reply_to: smtp.reply_to.clone() })
    }

    pub async fn send(&self, mail: &Mail<'_>) -> Result<(), String> {
        let from = Mailbox::new(Some(self.from_name.clone()), address(&self.from)?);
        let mut m = Message::builder().from(from).to(address(mail.to)?.into()).subject(mail.subject);
        if let Some(r) = &self.reply_to {
            m = m.reply_to(address(r)?.into());
        }
        let png = ContentType::parse("image/png").map_err(|e| e.to_string())?;
        let mark = Attachment::new_inline_with_name(MARK_CID.to_string(), "gryt.png".into()).body(MARK.to_vec(), png);
        let body = MultiPart::alternative().singlepart(SinglePart::plain(mail.text.to_string())).multipart(MultiPart::related().singlepart(SinglePart::html(mail.html.to_string())).singlepart(mark));
        let message = m.multipart(body).map_err(|e| e.to_string())?;
        self.transport.send(message).await.map(|_| ()).map_err(|e| e.to_string())
    }
}
