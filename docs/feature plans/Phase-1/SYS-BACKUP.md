# SYS-BACKUP - Backup and restore

- **Status**: Accepted as planned
- **Date**: 2026-11-25

> "Do not tell me you have backups; restore one."

## Added Features

- A scheduled job creates timestamped PostgreSQL backups outside the database container.
- Backups are written to storage separate from the database volume, with a documented retention window.
- A single documented command or script restores a backup into the running product.
- The restore procedure is tested by destroying data, restoring, and verifying that the product works on the previous data.
- The worst-case data loss is stated and follows from the backup schedule.
- Third-party tokens in backups are encrypted at rest, or the documentation states what protects them.

## Backup Decision

Use scheduled `pg_dump` backups to encrypted storage, with a documented restore path.

- Run the schedule from a cron job or Kubernetes CronJob, not from the database container.
- Write timestamped dumps outside the database volume and, where practical, outside the database host.
- Encrypt backups before they leave the trusted environment; if tokens are already encrypted by [SEC-CRYPTO](SEC-CRYPTO.md), state that the dump contains ciphertext and protect the key separately.
- Keep a retention policy that defines the restore point and the worst-case data loss; for example, hourly backups give a one-hour RPO.
- Use one documented restore command that stops writes, restores the dump, verifies the schema, and runs a smoke query.
- Store a checksum with each backup and verify it during restore.

Copying the database data directory is rejected for this project because it is harder to verify, ties the backup to a database version, and can capture an inconsistent state.

## Done When

- Timestamped database backups run on a schedule and are stored outside the database container.
- A single documented command or script restores a backup.
- The evaluator destroys data and sees a successful restore, with the product working on the previous data.
- The worst-case data loss is stated and follows from the schedule.
- Third-party tokens in backups are encrypted, or the documentation states what protects them.
- A backup failure is visible, and a failed backup is not silently treated as success.

## Risks

- Backups fail to trigger or silently produce an incomplete dump.
- Backups are stored along with the database, so losing the database loses the backups.
- Backups expose sensitive information, including tokens or personal data.
- The restore is never tested, or works only on an empty database.
- The retention window or schedule makes the stated worst-case data loss wrong.
- A key needed to decrypt backups is lost or stored beside the backups.

## References

- [Feature catalogue](../../../features.txt)
- [ADR-0004: PostgreSQL database](../../ADR/0004-use-postgresql-for-database.md)
- [SEC-CRYPTO](SEC-CRYPTO.md)
- [SYS-K8S](SYS-K8S.md)
- [SYS-RELEASE](SYS-RELEASE.md)
