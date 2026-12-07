# Legacy Database Import (`ROXI-22B`)

This runbook documents the read-only export from the legacy PHP PostgreSQL database (`../roxifile`) and the idempotent import into RoxiFile Rust via `legacy:import`.

## 1. Read-Only Export (from legacy PostgreSQL)

Always run the export with `default_transaction_read_only=on` so the legacy database is never modified:

```bash
PGOPTIONS="-c default_transaction_read_only=on" psql -h 127.0.0.1 -U "$LEGACY_DB_USER" -d roxifile -Atc "
SELECT json_build_object(
  'users', COALESCE((
    SELECT json_agg(json_build_object(
      'id', id,
      'name', name,
      'email', email,
      'email_verified_at', email_verified_at,
      'password', password,
      'created_at', created_at
    ) ORDER BY id) FROM users
  ), '[]'::json),
  'directories', COALESCE((
    SELECT json_agg(json_build_object(
      'id', id,
      'user_id', user_id,
      'parent_id', parent_id,
      'name', name,
      'deleted_at', deleted_at,
      'created_at', created_at
    ) ORDER BY id) FROM directories
  ), '[]'::json)
);
" > /tmp/roxifile-legacy-export.json
```

## 2. Dry-Run & Apply

By default, `legacy:import` executes inside a single PostgreSQL transaction and rolls back so you can inspect counts, conflicts, and invalid rows safely:

```bash
cargo run -- legacy:import /tmp/roxifile-legacy-export.json
```

When the dry-run report looks clean, commit the import:

```bash
cargo run -- legacy:import /tmp/roxifile-legacy-export.json --apply
```

## 3. Guarantees & Intentional Exclusions

- **Idempotent:** Imported rows are recorded in `legacy_import_map (entity, legacy_id, new_id)`. Re-running `--apply` skips already-imported rows.
- **Password compatibility:** Existing 60-character bcrypt hashes (`$2y$`, `$2a$`, `$2b$`) are preserved unchanged; non-bcrypt hashes are rejected.
- **Not imported:** Legacy MadelineProto sessions, 2FA secrets, super-admin flags, tags, and file rows without verified provider evidence are intentionally excluded and must be re-established cleanly.
