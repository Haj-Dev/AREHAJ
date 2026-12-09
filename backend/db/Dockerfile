FROM docker.io/library/postgres:19-alpine

COPY schema.sql /docker-entrypoint-initdb.d/schema.sql

COPY backup.sh /usr/bin/backup.sh
COPY cleanup_logs.sh /usr/bin/cleanup_logs.sh
COPY cleanup_unverified_users.sh /usr/bin/cleanup_unverified_users.sh
COPY restore_backup.sh /usr/bin/restore_backup.sh

RUN chmod 0755 /usr/bin/backup.sh /usr/bin/cleanup_logs.sh /usr/bin/cleanup_unverified_users.sh /usr/bin/restore_backup.sh

COPY crontab /etc/crontabs/postgres
RUN chmod 0600 /etc/crontabs/postgres && chown postgres:postgres /etc/crontabs/postgres

COPY postgresql.conf /etc/postgresql/postgresql.conf
RUN mkdir -p /var/log/postgresql && chown postgres:postgres /var/log/postgresql

COPY entrypoint.sh /usr/local/bin/cron-entrypoint.sh
RUN chmod 0755 /usr/local/bin/cron-entrypoint.sh

RUN touch /var/log/backup.log /var/log/unverified-users-cleanup.log \
 && chown postgres:postgres /var/log/backup.log /var/log/unverified-users-cleanup.log

RUN apk add --no-cache logrotate

COPY backup_logrotate /etc/logrotate.d/backup
RUN chmod 0644 /etc/logrotate.d/backup

# root crontab: rotate daily, before the backup job
RUN echo '55 23 * * * /usr/bin/flock -n /tmp/rotate.lock /usr/sbin/logrotate /etc/logrotate.conf' >> /etc/crontabs/root

ENTRYPOINT ["cron-entrypoint.sh"]
CMD ["postgres", "-c", "config_file=/etc/postgresql/postgresql.conf"]
