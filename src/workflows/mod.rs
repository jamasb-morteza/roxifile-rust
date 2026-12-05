use crate::{models::User, support::catalog::copy_workflow};
use laravel::{
    queue::Queueable,
    workflow::{Run, workflow},
};

#[derive(Queueable)]
pub struct CopyCatalogFile {
    pub user_id: u64,
    pub request_id: String,
    pub source_file_id: i64,
    pub target_directory_id: Option<i64>,
    pub target_name: Option<String>,
}

#[workflow(name = "roxifile.catalog.copy.v1")]
impl CopyCatalogFile {
    async fn handle(self, run: &Run) -> laravel::Result<i64> {
        run.step("copy catalog entry", async {
            let user = User::find_or_fail(self.user_id).await?;
            copy_workflow::copy_once(
                &user,
                &self.request_id,
                self.source_file_id,
                self.target_directory_id,
                self.target_name.as_deref(),
            )
            .await
        })
        .await
    }
}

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
            crate::support::catalog::migration::cutover(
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
