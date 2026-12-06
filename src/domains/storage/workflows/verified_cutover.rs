use crate::models::User;
use laravel::{
    queue::Queueable,
    workflow::{Run, workflow},
};

#[derive(Queueable)]
pub struct VerifiedStorageCutover {
    pub user_id: u64,
    pub request_id: String,
    pub file_id: i64,
    pub source_version: i32,
    pub destination_file_id: i64,
    pub destination_version: i32,
}

#[workflow(name = "roxifile.storage.verified-cutover.v1")]
impl VerifiedStorageCutover {
    async fn handle(self, run: &Run) -> laravel::Result<i32> {
        run.step("cut over verified catalog placement", async {
            let user = User::find_or_fail(self.user_id).await?;
            crate::domains::storage::migration::cutover(
                &user,
                &self.request_id,
                self.file_id,
                self.source_version,
                self.destination_file_id,
                self.destination_version,
            )
            .await
        })
        .await
    }
}
