//! Outbound SMTP mailer for password-reset OTP emails.

use lettre::{
    message::header::ContentType, transport::smtp::authentication::Credentials, AsyncSmtpTransport, AsyncTransport,
    Message, Tokio1Executor,
};

struct SmtpConfig {
    host: String,
    port: u16,
    user: String,
    pass: String,
    from: String,
    tls_mode: TlsMode,
}

enum TlsMode {
    StartTls,
    ImplicitTls,
    None,
}

impl SmtpConfig {
    fn from_env() -> Result<Self, String> {
        let host = std::env::var("SMTP_HOST").unwrap_or_default().trim().to_string();
        if host.is_empty() {
            return Err("SMTP is not configured on this server".into());
        }
        let port: u16 = std::env::var("SMTP_PORT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(587);
        let user = std::env::var("SMTP_USER").unwrap_or_default().trim().to_string();
        let pass = std::env::var("SMTP_PASS").unwrap_or_default();
        let from = std::env::var("SMTP_FROM")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| user.clone());
        if from.is_empty() {
            return Err("SMTP_FROM or SMTP_USER must be configured".into());
        }
        let tls_mode = match std::env::var("SMTP_TLS").unwrap_or_default().trim().to_lowercase().as_str() {
            "tls" | "smtps" | "implicit" => TlsMode::ImplicitTls,
            "none" | "plain" => TlsMode::None,
            "starttls" => TlsMode::StartTls,
            _ if port == 465 => TlsMode::ImplicitTls,
            _ => TlsMode::StartTls,
        };
        Ok(Self { host, port, user, pass, from, tls_mode })
    }
}

pub async fn send_reset_otp(to_email: &str, username: &str, code: &str) -> Result<(), String> {
    // Hook for automated tests so they can capture the generated OTP without a live SMTP server.
    if let Ok(path) = std::env::var("FERROCHAT_TEST_OTP_FILE") {
        if !path.is_empty() {
            std::fs::write(&path, format!("{to_email}|{code}"))
                .map_err(|e| format!("Failed to write test OTP: {e}"))?;
            return Ok(());
        }
    }

    let cfg = SmtpConfig::from_env()?;
    let from = cfg.from.parse().map_err(|_| "Invalid SMTP_FROM address".to_string())?;
    let to = to_email.parse().map_err(|_| "Invalid email address".to_string())?;
    let body = format!(
        "สวัสดี {username},\n\n\
         รหัส OTP สำหรับตั้งรหัสผ่านใหม่ของบัญชี FerroChat คือ:\n\n\
         {code}\n\n\
         รหัสนี้จะหมดอายุภายใน 10 นาที\n\
         หากคุณไม่ได้เป็นผู้ร้องขอ กรุณาเพิกเฉยต่ออีเมลฉบับนี้"
    );

    let email = Message::builder()
        .from(from)
        .to(to)
        .subject("รหัสยืนยันรีเซ็ตรหัสผ่าน FerroChat")
        .header(ContentType::TEXT_PLAIN)
        .body(body)
        .map_err(|e| format!("Failed to build email: {e}"))?;

    let mut builder = match cfg.tls_mode {
        TlsMode::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&cfg.host)
            .map_err(|e| format!("SMTP relay error: {e}"))?
            .port(cfg.port),
        TlsMode::ImplicitTls => AsyncSmtpTransport::<Tokio1Executor>::relay(&cfg.host)
            .map_err(|e| format!("SMTP relay error: {e}"))?
            .port(cfg.port),
        TlsMode::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&cfg.host).port(cfg.port),
    };
    if !cfg.user.is_empty() {
        builder = builder.credentials(Credentials::new(cfg.user, cfg.pass));
    }
    let mailer = builder.build();
    mailer.send(email).await.map_err(|e| {
        eprintln!("SMTP send error: {e}");
        "Failed to send verification email".to_string()
    })?;
    Ok(())
}
