pub struct ManagedPolicy {
    pub label: String,
    pub username: String,
    pub quota_mib: i64,
    pub max_file_mib: i64,
    pub max_users: i64,
    pub state: String,
    pub allow_channel_drives: Option<bool>,
    pub allow_group_drives: Option<bool>,
    pub allow_inbox: Option<bool>,
}
