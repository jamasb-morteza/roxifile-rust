use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE TABLE catalog_copy_receipts (
        user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
        request_id UUID NOT NULL,
        source_file_id BIGINT NOT NULL CHECK(source_file_id>0),
        target_directory_id BIGINT CHECK(target_directory_id>0),
        target_name TEXT CHECK(octet_length(target_name) BETWEEN 1 AND 255),
        result_file_id BIGINT NOT NULL CHECK(result_file_id>0),
        created_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
        PRIMARY KEY(user_id,request_id)
    )").statement().await?;
    Ok(())
}
