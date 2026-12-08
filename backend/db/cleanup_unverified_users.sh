#!/bin/sh
set -eu

: "${POSTGRES_USER:?POSTGRES_USER is required}"
: "${POSTGRES_DB:?POSTGRES_DB is required}"

export PGPASSWORD="${PGPASSWORD:-${POSTGRES_PASSWORD:-}}"

psql \
    --host=localhost \
    --username="$POSTGRES_USER" \
    --dbname="$POSTGRES_DB" \
    --no-psqlrc \
    --set=ON_ERROR_STOP=1 \
    --command="DELETE FROM users
               WHERE email IS NOT NULL
                 AND verified IS NOT TRUE
                 AND created_at < now() - INTERVAL '7 days';"
