use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("upload_transfers", |table| {
            table.text("ingress_integrity").default("legacy");
            table.check(
                "upload_transfers_ingress_integrity_check",
                db::raw!("ingress_integrity IN ('legacy','verified')"),
            );
        })
        .await?;

    tx.schema()
        .create("upload_source_part_digests", |table| {
            table.big_integer("transfer_id");
            table.big_integer("part_index");
            table.big_integer("start_byte");
            table.big_integer("end_byte");
            table.binary("digest");

            table.primary(["transfer_id", "part_index"]);
            table.check(
                "upload_source_part_digests_part_index_check",
                db::raw!("part_index BETWEEN 0 AND 4294967295"),
            );
            table.check(
                "upload_source_part_digests_start_byte_check",
                db::raw!("start_byte >= 0"),
            );
            table.check(
                "upload_source_part_digests_check",
                db::raw!("end_byte > start_byte"),
            );
            table.check(
                "upload_source_part_digests_digest_check",
                db::raw!("octet_length(digest)=32"),
            );
            table
                .foreign("transfer_id")
                .references("upload_transfers", "id")
                .name("upload_source_part_digests_transfer_id_fkey")
                .restrict_on_delete();
        })
        .await?;

    Ok(())
}
