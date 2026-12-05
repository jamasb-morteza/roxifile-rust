use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE TABLE storage_cutover_receipts (
        user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
        request_id UUID NOT NULL,
        file_id BIGINT NOT NULL CHECK(file_id>0),
        source_version INTEGER NOT NULL CHECK(source_version BETWEEN 1 AND 99),
        destination_file_id BIGINT NOT NULL CHECK(destination_file_id>0 AND destination_file_id<>file_id),
        destination_version INTEGER NOT NULL CHECK(destination_version BETWEEN 1 AND 100),
        source_object_id BIGINT NOT NULL CHECK(source_object_id>0),
        destination_object_id BIGINT NOT NULL CHECK(destination_object_id>0 AND destination_object_id<>source_object_id),
        result_version INTEGER NOT NULL CHECK(result_version=source_version+1),
        created_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
        PRIMARY KEY(user_id,request_id)
    )").statement().await?;
    Ok(())
}
