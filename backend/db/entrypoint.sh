#!/bin/sh
set -e

# start BusyBox cron in the background (as root)
crond -b -l 8

# hand off to the official entrypoint, which inits the DB and
# then runs postgres as the postgres user
exec docker-entrypoint.sh "$@"
