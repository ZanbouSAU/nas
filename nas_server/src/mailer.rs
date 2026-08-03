//! SMTP 邮件发送适配器。
//!
//! 只支持隐式 TLS 或强制 STARTTLS；验证码邮件的构造和网络发送在此集中处理，
//! 使认证模块无需接触 SMTP 凭据。

use std::time::Duration;

use anyhow::{Context, bail};
use lettre::{
    Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, header::ContentType},
    transport::smtp::authentication::Credentials,
};

use crate::{
    config::{EmailConfig, SmtpTlsMode},
    verification::VerificationPurpose,
};

#[derive(Clone)]
pub struct Mailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    application_name: String,
}

impl Mailer {
    pub fn new(config: &EmailConfig) -> anyhow::Result<Self> {
        let mut builder = match config.smtp_tls_mode {
            SmtpTlsMode::Implicit => AsyncSmtpTransport::<Tokio1Executor>::relay(&config.smtp_host),
            SmtpTlsMode::StartTls => {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.smtp_host)
            }
        }
        .context("SMTP TLS 配置无效")?
        .port(config.smtp_port)
        .timeout(Some(Duration::from_secs(15)));

        if !config.smtp_username.is_empty() {
            builder = builder.credentials(Credentials::new(
                config.smtp_username.clone(),
                config.smtp_password.clone(),
            ));
        }

        let from = config
            .smtp_from
            .parse::<Mailbox>()
            .context("SMTP_FROM 不是有效的邮箱地址")?;
        if config.application_name.trim().is_empty()
            || config.application_name.chars().any(char::is_control)
        {
            bail!("EMAIL_APPLICATION_NAME 不能为空或包含控制字符");
        }

        Ok(Self {
            transport: builder.build(),
            from,
            application_name: config.application_name.clone(),
        })
    }

    pub async fn send_verification_code(
        &self,
        recipient: &str,
        purpose: VerificationPurpose,
        code: &str,
        ttl_minutes: i64,
    ) -> anyhow::Result<()> {
        // 用户输入只能是纯地址，不能携带显示名或其他邮箱头语法。
        let recipient = recipient.parse::<Address>().context("收件邮箱地址无效")?;
        let action = purpose.email_action();
        let subject = format!("{}：{}验证码", self.application_name, action);
        let body = format!(
            "{app}\n\n你正在进行：{action}\n验证码：{code}\n\n验证码将在 {ttl} 分钟后失效，且只能使用一次。\n如果这不是你的操作，请忽略此邮件。不要将验证码告诉任何人。\n",
            app = self.application_name,
            ttl = ttl_minutes,
        );
        let message = Message::builder()
            .from(self.from.clone())
            .to(Mailbox::new(None, recipient))
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(body)
            .context("构建验证码邮件失败")?;

        self.transport
            .send(message)
            .await
            .map(|_| ())
            .context("SMTP 发送验证码失败")
    }
}
