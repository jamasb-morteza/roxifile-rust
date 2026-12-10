use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public")
        .statement()
        .await?;
    // Fail if a pre-existing installation is incompatible with the search contract.
    tx.query("SELECT public.similarity('roxifile', 'roxifile')")
        .statement()
        .await?;
    Ok(())
}
