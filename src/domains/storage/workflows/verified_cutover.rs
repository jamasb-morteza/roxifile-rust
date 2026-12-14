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
        use tracing::Instrument as _;

        let workflow_id = format!("roxifile.storage.verified-cutover.v1:{}", self.request_id);
        crate::observability::correlation::bind_workflow_context(
            "roxifile.storage.verified-cutover.v1",
            &workflow_id,
            &self.request_id,
        );
        let span = crate::observability::correlation::workflow_span(
            "roxifile.storage.verified-cutover.v1",
            &workflow_id,
            &self.request_id,
        );
        let result = async {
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
        .instrument(span)
        .await;
        if let Err(ref err) = result {
            crate::observability::correlation::record_error(err);
        }
        result
    }
}
