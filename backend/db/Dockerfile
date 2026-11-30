FROM docker.io/library/postgres:19-alpine

# Runs on first initialization of the data directory.
COPY init.sql /docker-entrypoint-initdb.d/init.sql
