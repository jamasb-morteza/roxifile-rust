use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub encrypted: bool,
    pub role: String,
    pub unread_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceMemberSummary {
    pub user_id: String,
    pub name: String,
    pub email: String,
    pub role: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceInvitationSummary {
    pub id: String,
    pub email: String,
    pub role: String,
    pub state: String,
    pub expires_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreatedWorkspaceInvitation {
    pub invitation: WorkspaceInvitationSummary,
    pub token: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceItemSummary {
    pub file_id: String,
    pub added_by_user_id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceCommentSummary {
    pub id: String,
    pub file_id: Option<String>,
    pub author_user_id: String,
    pub body: String,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceActivitySummary {
    pub id: String,
    pub actor_user_id: String,
    pub action: String,
    pub summary: String,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceDetail {
    pub id: String,
    pub name: String,
    pub description: String,
    pub encrypted: bool,
    pub actor_id: String,
    pub role: String,
    pub unread_count: i64,
    pub members: Vec<WorkspaceMemberSummary>,
    pub invitations: Vec<WorkspaceInvitationSummary>,
    pub items: Vec<WorkspaceItemSummary>,
    pub comments: Vec<WorkspaceCommentSummary>,
    pub activity: Vec<WorkspaceActivitySummary>,
}

pub fn role_rank(role: &str) -> Option<u8> {
    match role {
        "viewer" => Some(0),
        "downloader" => Some(1),
        "uploader" => Some(2),
        "editor" => Some(3),
        "manager" => Some(4),
        "owner" => Some(5),
        _ => None,
    }
}

pub fn permits(actor_role: &str, minimum_role: &str) -> bool {
    matches!((role_rank(actor_role), role_rank(minimum_role)), (Some(a), Some(m)) if a >= m)
}

pub fn can_assign_role(actor_role: &str, target_role: &str) -> bool {
    match actor_role {
        "owner" => matches!(target_role, "viewer" | "downloader" | "uploader" | "editor" | "manager"),
        "manager" => matches!(target_role, "viewer" | "downloader" | "uploader" | "editor"),
        _ => false,
    }
}

pub fn can_manage_member(actor_id: i64, actor_role: &str, target_id: i64, target_role: &str) -> bool {
    actor_id != target_id && target_role != "owner" && can_assign_role(actor_role, target_role)
}

pub fn validate_workspace_name(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid workspace name."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_workspace_description(raw: Option<&str>) -> laravel::Result<String> {
    let text = raw.unwrap_or("").trim();
    if text.chars().count() > 500 || text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(laravel::abort_with(422, "Invalid workspace description."));
    }
    Ok(text.to_owned())
}

pub fn validate_email(raw: &str) -> laravel::Result<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.len() > 255 || !lower.contains('@') || lower.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid member email."));
    }
    Ok(lower)
}

pub fn validate_comment_body(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 4000 {
        return Err(laravel::abort_with(422, "Comment must be between 1 and 4000 bytes."));
    }
    Ok(trimmed.to_owned())
}
