# Restore a database backup

Run this with the `db` service running. Pass the backup's path inside the container:

```sh
docker compose exec <db-container> /usr/bin/restore_backup.sh /var/backup/<db>_backup_YYYY-MM-DD.sql.gz
```

Replace the filename with the backup you want to restore. The archive must exist inside the <db-container>; scheduled backups use `/var/backup/`.

The script checks the gzip archive, then drops and recreates the configured database before restoring it. This replaces the database's current contents. With Podman, use `podman compose` in place of `docker compose`.
