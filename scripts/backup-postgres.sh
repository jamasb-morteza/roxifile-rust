#!/usr/bin/env bash
set -euo pipefail

umask 077

if [[ -z "${DATABASE_URL:-}" ]]; then
    echo "DATABASE_URL must be set to take a backup." >&2
    exit 2
fi

backup_dir="${ROXIFILE_BACKUP_DIR:-/var/backups/roxifile}"
retention_days="${ROXIFILE_BACKUP_RETENTION_DAYS:-14}"
prefix="${ROXIFILE_BACKUP_PREFIX:-roxifile}"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$backup_dir"
chmod 0700 "$backup_dir"

archive_path="$backup_dir/${prefix}-${stamp}.dump"
tmp_path="${archive_path}.tmp"

cleanup() {
    rm -f -- "$tmp_path"
}
trap cleanup EXIT

pg_dump \
    --dbname="$DATABASE_URL" \
    --format=custom \
    --no-owner \
    --no-privileges \
    --file="$tmp_path"

# Verify archive structure before publishing or computing checksum.
pg_restore --list "$tmp_path" >/dev/null

mv -f -- "$tmp_path" "$archive_path"
(
    cd "$backup_dir"
    sha256sum "$(basename "$archive_path")" >"$(basename "$archive_path").sha256"
)

if [[ "$retention_days" =~ ^[0-9]+$ ]] && [[ "$retention_days" -gt 0 ]]; then
    find "$backup_dir" -maxdepth 1 -type f \
        \( -name "${prefix}-*.dump" -o -name "${prefix}-*.dump.sha256" \) \
        -mtime "+$retention_days" -delete
fi

printf '%s\n' "$archive_path"
