#!/bin/bash
# Configuration

DB_HOST="localhost"
BACKUP_DIR="/var/backup"
BACKUP_FILE="${BACKUP_DIR}/${DB_NAME}_backup_${DATE}.sql.gz"
PGPASSWORD="${PGPASSWORD:-$POSTGRES_PASSWORD}"
DB_NAME="${DB_NAME:-$POSTGRES_DB}"

DATE=$(date +%F)

mkdir -p "$BACKUP_DIR"

# Perform backup using pg_dump and compress with gzip
# Ensure .pgpass file exists or use PGPASSWORD environment variable
pg_dump -h "$DB_HOST" -U "$POSTGRES_USER" "$DB_NAME" | gzip > "$BACKUP_FILE"

# Optional: Remove backups older than 7 days
find "$BACKUP_DIR" -name "${DB_NAME}_backup_*.sql.gz" -mtime +7 -delete

echo "Backup completed: $BACKUP_FILE"   