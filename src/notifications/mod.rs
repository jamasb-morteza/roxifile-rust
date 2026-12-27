use laravel::mail::Message as MailMessage;
use laravel::model::create;
use laravel::notification;
use laravel::notification::{Mail, Selected};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::domains::identity::system_messaging;
use crate::models::{AccountSecurityAuditLog, AccountTelegramIdentity, User};

#[derive(Clone, Copy, Debug)]
pub struct TelegramSystemChannel;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TelegramAlertMessage {
    pub purpose: String,
    pub body: String,
}

#[notification::channel(name = "roxifile_telegram_system")]
impl TelegramSystemChannel {
    async fn send(user_id: u64, message: TelegramAlertMessage) -> laravel::Result<()> {
        if !system_messaging::is_telegram_code_delivery_ready().await? {
            return Ok(());
        }
        let Some(identity) = AccountTelegramIdentity::find(user_id).await? else {
            return Ok(());
        };
        if identity.telegram_user_id.is_none() && identity.username.is_none() {
            return Ok(());
        }
        let user_i64 = i64::try_from(user_id).ok();
        if let Err(error) = system_messaging::dispatch_system_message(
            user_i64,
            identity.telegram_user_id,
            identity.username.as_deref(),
            &message.purpose,
            &message.body,
        )
        .await
        {
            tracing::warn!(
                user_id,
                purpose = %message.purpose,
                error = %error,
                "Optional Telegram notification channel skipped"
            );
        }
        Ok(())
    }

    fn check(message: &TelegramAlertMessage) -> laravel::Result<()> {
        if message.purpose.trim().is_empty() || message.purpose.chars().count() > 32 {
            return Err(laravel::abort_with(
                500,
                "Telegram notification purpose must be 1..=32 characters.",
            ));
        }
        if message.body.trim().is_empty() || message.body.chars().count() > 4096 {
            return Err(laravel::abort_with(
                500,
                "Telegram notification body must be 1..=4096 characters.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DatabaseAlertChannel;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DatabaseAlertMessage {
    pub category: String,
    pub event_type: String,
    pub summary: String,
    pub metadata: serde_json::Value,
}

#[notification::channel(name = "roxifile_database_alert")]
impl DatabaseAlertChannel {
    async fn send(user_id: u64, message: DatabaseAlertMessage) -> laravel::Result<()> {
        let prefixed = format!("notify.{}", message.event_type.trim());
        let event_type: String = prefixed.chars().take(64).collect();
        let summary: String = message.summary.trim().chars().take(255).collect();
        let _ = create!(AccountSecurityAuditLog {
            actor_user_id: None::<u64>,
            target_user_id: Some(user_id),
            event_type,
            summary,
            metadata: message.metadata,
        })
        .await?;
        Ok(())
    }

    fn check(message: &DatabaseAlertMessage) -> laravel::Result<()> {
        if message.category.trim().is_empty() || message.event_type.trim().is_empty() {
            return Err(laravel::abort_with(
                500,
                "Database notification category and event_type are required.",
            ));
        }
        if message.summary.trim().is_empty() || message.summary.chars().count() > 255 {
            return Err(laravel::abort_with(
                500,
                "Database notification summary must be 1..=255 characters.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct SecurityAlertNotification {
    pub event_type: String,
    pub summary: String,
    pub actor_user_id: Option<i64>,
    pub persist_database: bool,
}

#[notification]
impl SecurityAlertNotification {
    fn channels(&self, _user: &User, channels: &mut Selected<Self, User>) {
        channels.add(Mail);
        channels.add(TelegramSystemChannel);
        if self.persist_database {
            channels.add(DatabaseAlertChannel);
        }
    }

    fn mail(&self, user: &User) -> MailMessage {
        MailMessage::new()
            .subject(format!("RoxiFile Security Alert: {}", self.event_type))
            .text(format!(
                "Hello {},\n\nA security event was recorded on your RoxiFile account ({}):\n{}\n",
                user.name, self.event_type, self.summary
            ))
    }

    #[via(TelegramSystemChannel)]
    fn telegram(&self, _user: &User) -> TelegramAlertMessage {
        TelegramAlertMessage {
            purpose: "security_alert".to_owned(),
            body: format!("RoxiFile security alert ({}): {}", self.event_type, self.summary),
        }
    }

    #[via(DatabaseAlertChannel)]
    fn database(&self, _user: &User) -> DatabaseAlertMessage {
        DatabaseAlertMessage {
            category: "security".to_owned(),
            event_type: self.event_type.clone(),
            summary: self.summary.chars().take(255).collect(),
            metadata: json!({
                "category": "security",
                "actor_user_id": self.actor_user_id,
            }),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SharingAlertNotification {
    pub workspace_id: i64,
    pub workspace_name: String,
    pub role: String,
    pub invited_by_name: String,
}

#[notification]
impl SharingAlertNotification {
    fn mail(&self, user: &User) -> MailMessage {
        MailMessage::new()
            .subject(format!("RoxiFile Workspace Invitation: {}", self.workspace_name))
            .text(format!(
                "Hello {},\n\n{} invited you to workspace \"{}\" with role \"{}\".\n",
                user.name, self.invited_by_name, self.workspace_name, self.role
            ))
    }

    #[via(TelegramSystemChannel)]
    fn telegram(&self, _user: &User) -> TelegramAlertMessage {
        TelegramAlertMessage {
            purpose: "sharing_alert".to_owned(),
            body: format!(
                "{} invited you to RoxiFile workspace \"{}\" as {}.",
                self.invited_by_name, self.workspace_name, self.role
            ),
        }
    }

    #[via(DatabaseAlertChannel)]
    fn database(&self, _user: &User) -> DatabaseAlertMessage {
        let summary: String = format!(
            "{} invited you to workspace \"{}\" as {}",
            self.invited_by_name, self.workspace_name, self.role
        )
        .chars()
        .take(255)
        .collect();
        DatabaseAlertMessage {
            category: "sharing".to_owned(),
            event_type: "workspace.invited".to_owned(),
            summary,
            metadata: json!({
                "category": "sharing",
                "workspace_id": self.workspace_id,
                "role": self.role,
            }),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TransferAlertNotification {
    pub transfer_id: i64,
    pub stage: String,
    pub bytes: Option<i64>,
}

#[notification]
impl TransferAlertNotification {
    fn mail(&self, user: &User) -> MailMessage {
        let size_note = self.bytes.map(|b| format!(" ({b} bytes)")).unwrap_or_default();
        MailMessage::new()
            .subject(format!("RoxiFile Transfer #{}: {}", self.transfer_id, self.stage))
            .text(format!(
                "Hello {},\n\nYour RoxiFile transfer #{} reached state \"{}\"{}.\n",
                user.name, self.transfer_id, self.stage, size_note
            ))
    }

    #[via(TelegramSystemChannel)]
    fn telegram(&self, _user: &User) -> TelegramAlertMessage {
        let size_note = self.bytes.map(|b| format!(" ({b} bytes)")).unwrap_or_default();
        TelegramAlertMessage {
            purpose: "transfer_alert".to_owned(),
            body: format!(
                "RoxiFile transfer #{} is {}{}.",
                self.transfer_id, self.stage, size_note
            ),
        }
    }

    #[via(DatabaseAlertChannel)]
    fn database(&self, _user: &User) -> DatabaseAlertMessage {
        let summary: String = format!("Transfer #{} transitioned to {}", self.transfer_id, self.stage)
            .chars()
            .take(255)
            .collect();
        DatabaseAlertMessage {
            category: "transfer".to_owned(),
            event_type: format!("transfer.{}", self.stage),
            summary,
            metadata: json!({
                "category": "transfer",
                "transfer_id": self.transfer_id,
                "stage": self.stage,
                "bytes": self.bytes,
            }),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ManagedOpsAlertNotification {
    pub managed_account_id: i64,
    pub account_label: String,
    pub severity: String,
    pub category: String,
    pub message: String,
}

#[notification]
impl ManagedOpsAlertNotification {
    fn mail(&self, user: &User) -> MailMessage {
        MailMessage::new()
            .subject(format!(
                "RoxiFile Managed Telegram Alert [{}]: {}",
                self.severity.to_ascii_uppercase(),
                self.account_label
            ))
            .text(format!(
                "Hello {},\n\nOperational alert for managed account \"{}\" (#{}, category: {}, severity: {}):\n{}\n",
                user.name, self.account_label, self.managed_account_id, self.category, self.severity, self.message
            ))
    }

    #[via(TelegramSystemChannel)]
    fn telegram(&self, _user: &User) -> TelegramAlertMessage {
        TelegramAlertMessage {
            purpose: "managed_ops_alert".to_owned(),
            body: format!(
                "RoxiFile managed alert [{}] ({}): {}",
                self.severity, self.account_label, self.message
            ),
        }
    }

    #[via(DatabaseAlertChannel)]
    fn database(&self, _user: &User) -> DatabaseAlertMessage {
        let summary: String = format!("[{}] {}: {}", self.severity, self.account_label, self.message)
            .chars()
            .take(255)
            .collect();
        DatabaseAlertMessage {
            category: "managed_ops".to_owned(),
            event_type: format!("managed_ops.{}", self.category),
            summary,
            metadata: json!({
                "category": "managed_ops",
                "managed_account_id": self.managed_account_id,
                "severity": self.severity,
                "alert_category": self.category,
            }),
        }
    }
}
