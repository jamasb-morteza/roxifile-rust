use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("files", |table| {
            table.jsonb("custom_metadata").default(db::raw!("'{{}}'::jsonb"));
            table.big_integer("metadata_revision").default(0);

            table.check(
                "files_custom_metadata_check",
                db::raw!(
                    "jsonb_typeof(custom_metadata)='object' AND octet_length(custom_metadata::text)<=8192"
                ),
            );
            table.check(
                "files_metadata_revision_check",
                db::raw!("metadata_revision>=0"),
            );
        })
        .await?;

    Ok(())
}
