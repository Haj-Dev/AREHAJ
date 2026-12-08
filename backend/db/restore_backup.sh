#!/bin/sh
set -e

BACKUP_FILE="$1"
DB_HOST="localhost"
DB_NAME="${DB_NAME:-$POSTGRES_DB}"
export PGPASSWORD="${PGPASSWORD:-$POSTGRES_PASSWORD}"

if [ -z "$BACKUP_FILE" ] || [ ! -f "$BACKUP_FILE" ]; then
    echo "Usage: $0 /var/backup/<db>_backup_YYYY-MM-DD.sql.gz" >&2
    exit 1
fi

# check the archive is intact before destroying anything
gzip -t "$BACKUP_FILE"

# connect to the maintenance DB, since you can't drop the DB you're connected to
psql -h "$DB_HOST" -U "$POSTGRES_USER" -d postgres -v ON_ERROR_STOP=1 <<EOF
DROP DATABASE IF EXISTS "$DB_NAME" WITH (FORCE);
CREATE DATABASE "$DB_NAME" OWNER "$POSTGRES_USER";
EOF

# replay the dump in a single transaction: all or nothing
gunzip -c "$BACKUP_FILE" | psql -h "$DB_HOST" -U "$POSTGRES_USER" -d "$DB_NAME" \
    -v ON_ERROR_STOP=1 --single-transaction

echo "Restore completed from: $BACKUP_FILE"