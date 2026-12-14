use crate::domains::catalog::copy_workflow;
use crate::models::User;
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
        use tracing::Instrument as _;

        let workflow_id = format!("roxifile.catalog.copy.v1:{}", self.request_id);
        crate::observability::correlation::bind_workflow_context(
            "roxifile.catalog.copy.v1",
            &workflow_id,
            &self.request_id,
        );
        let span = crate::observability::correlation::workflow_span(
            "roxifile.catalog.copy.v1",
            &workflow_id,
            &self.request_id,
        );
        let result = async {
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
        .instrument(span)
        .await;
        if let Err(ref err) = result {
            crate::observability::correlation::record_error(err);
        }
        result
    }
}
