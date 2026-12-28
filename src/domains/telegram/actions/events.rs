use crate::domains::telegram::dto::connection_details::TelegramConnectionEventItem;
use crate::models::TelegramConnectionEvent;
use laravel::db;
use laravel::time::Timestamp;
use serde_json::Value;

#[cfg_attr(not(any(test, feature = "grammers-client")), allow(dead_code))]
pub(crate) fn mask_phone(raw: &str) -> Option<String> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 6 {
        return None;
    }
    if digits.len() >= 10 {
        let last4 = &digits[digits.len() - 4..];
        if digits.len() == 11 && digits.starts_with('1') {
            return Some(format!("+1 ••• ••• {last4}"));
        }
        let cc = &digits[..2];
        return Some(format!("+{cc} ••• ••• {last4}"));
    }
    let cc = &digits[..2];
    let last2 = &digits[digits.len() - 2..];
    Some(format!("+{cc} ••• {last2}"))
}

#[cfg_attr(not(any(test, feature = "grammers-client")), allow(dead_code))]
pub(crate) fn sanitize_display_name(raw: Option<&str>) -> Option<String> {
    let collapsed = raw?
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let clean: String = collapsed.chars().filter(|c| !c.is_control()).take(200).collect();
    (!clean.trim().is_empty()).then(|| clean.trim().to_owned())
}

#[cfg_attr(not(any(test, feature = "grammers-client")), allow(dead_code))]
pub(crate) fn sanitize_username(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().trim_start_matches('@');
    let clean: String = trimmed.chars().filter(|c| !c.is_control()).take(64).collect();
    (!clean.is_empty()).then_some(clean)
}

fn clamp_summary(summary: &str) -> String {
    summary.trim().chars().filter(|c| !c.is_control()).take(255).collect()
}

pub(crate) async fn record(
    user_id: i64,
    session_id: i64,
    event_kind: &str,
    severity: &str,
    reason_code: Option<&str>,
    summary: &str,
    metadata: Value,
) {
    let kind: String = event_kind.chars().take(64).collect();
    let sev = match severity {
        "warning" | "error" => severity,
        _ => "info",
    };
    let clean_reason = reason_code
        .map(|code| code.trim().chars().take(64).collect::<String>())
        .filter(|code| !code.is_empty());
    let clean_summary = clamp_summary(summary);
    let meta = if metadata.is_object() {
        metadata.to_string()
    } else {
        "{}".to_owned()
    };
    if let Err(err) = db::query!(
        "INSERT INTO telegram_connection_events
         (session_id, user_id, event_kind, severity, reason_code, summary, metadata)
         SELECT {session_id}, {user_id}, {kind}, {sev}, {clean_reason}, {clean_summary}, CAST({meta} AS jsonb)
         WHERE EXISTS (SELECT 1 FROM telegram_sessions WHERE id={session_id} AND user_id={user_id})"
    )
    .insert()
    .await
    {
        tracing::warn!(
            event_kind = %kind,
            detail = %crate::domains::telegram::services::privacy::redact_log_text(&err.to_string()),
            "Failed to record telegram connection event"
        );
    }
}

pub(crate) async fn list_for_session(
    user_id: i64,
    session_id: i64,
    limit: i64,
) -> laravel::Result<Vec<TelegramConnectionEventItem>> {
    let uid = u64::try_from(user_id).map_err(|_| laravel::abort_with(400, "Invalid owner."))?;
    let bounded = u64::try_from(limit.clamp(1, 100)).unwrap_or(100);
    let rows = TelegramConnectionEvent::query()
        .filter(TelegramConnectionEvent::user_id.eq(uid) & TelegramConnectionEvent::session_id.eq(session_id))
        .order_by(TelegramConnectionEvent::id.desc())
        .limit(bounded)
        .get()
        .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let created_at = Timestamp::from_second(row.created_at.as_second())
                .map(|ts| ts.to_string())
                .unwrap_or_else(|_| row.created_at.to_string());
            TelegramConnectionEventItem {
                id: row.id.to_string(),
                event_kind: row.event_kind,
                severity: row.severity.as_str().to_owned(),
                reason_code: row.reason_code,
                summary: row.summary,
                metadata: row.metadata,
                created_at,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_phone_hides_middle_digits_for_iran_us_and_international_numbers() {
        let ir = mask_phone("+989382208977").unwrap();
        assert_eq!(ir, "+98 ••• ••• 8977");
        assert!(!ir.contains("38220"));

        let ir_digits = mask_phone("98 938 220 8977").unwrap();
        assert_eq!(ir_digits, "+98 ••• ••• 8977");

        let us = mask_phone("+12025550198").unwrap();
        assert_eq!(us, "+1 ••• ••• 0198");
        assert!(!us.contains("202555"));

        let de = mask_phone("+4915123456789").unwrap();
        assert_eq!(de, "+49 ••• ••• 6789");
        assert!(!de.contains("1512345"));

        let short = mask_phone("123456").unwrap();
        assert_eq!(short, "+12 ••• 56");
        assert!(!short.contains("34"));

        assert_eq!(mask_phone("12345"), None);
        assert_eq!(mask_phone(""), None);
    }

    #[test]
    fn sanitize_profile_fields_trim_and_bound() {
        assert_eq!(
            sanitize_display_name(Some("  Morteza   Jamasb \n")),
            Some("Morteza Jamasb".to_owned())
        );
        assert_eq!(sanitize_display_name(Some("   ")), None);
        assert_eq!(sanitize_username(Some("  @@roxifile  ")), Some("roxifile".to_owned()));
        assert_eq!(sanitize_username(Some("@")), None);
    }
}
