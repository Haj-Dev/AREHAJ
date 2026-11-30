# SEC-CRYPTO - Encryption at rest

- **Status**: Accepted as planned
- **Date**: 2026-11-25

> "Assume an attacker obtains the database. Limit what the dump reveals."

## Added Features

- A pre-encryption database dump is captured and reviewed to identify the sensitive fields, starting with delegated third-party OAuth tokens.
- Third-party tokens are encrypted at rest with an authenticated cipher before they are stored; the evaluator can read ciphertext in the database.
- The encryption key is supplied outside the source, the repository, and the database, and its provisioning is documented.
- Tokens never appear in clear or encrypted form in the logs of a full AREA run.
- A documented key-rotation procedure covers the previous key and the data encrypted with it.
- A tampered ciphertext is detected and refused when one byte is altered.

## Encryption Decision

Encrypt token fields at the application boundary with an authenticated cipher; do not rely on storage-level encryption alone.

- Use an AEAD construction such as AES-256-GCM or XChaCha20-Poly1305 so tampering is detected rather than silently decrypted.
- Store the nonce, ciphertext, and authentication tag together in the token column, and include a key identifier so rotation can select the correct key.
- Load the key from the environment or an orchestrated secret, never from a committed file, the repository, or the database.
- Log token presence and metadata only; never the token, its ciphertext, or the key.
- Treat the key store and backups as part of the same threat model: a database dump without the key must not reveal usable tokens.
- Document what rotation does to existing rows, including re-encryption or dual-read behavior during the transition.

Relying only on volume or managed-disk encryption is rejected for this project because it does not protect against a logical dump, a stolen backup, or an operator with database read access.

## Done When

- The group shows what a database dump exposed before encryption and identifies the sensitive data.
- Third-party tokens are encrypted at rest with an authenticated cipher, and the evaluator reads ciphertext in the database.
- The key lives outside the source, the repository, and the database, and its provisioning is documented.
- No token, in clear or encrypted form, appears in the logs of a full AREA run.
- Key rotation is documented, including what happens to data encrypted with the previous key.
- A tampered token is detected and refused when the evaluator alters one byte.

## Risks

- Accidental exposure through weak encryption, a reused nonce, or unsafe key handling.
- Losing the key makes encrypted tokens unrecoverable; rotation and recovery procedures must be tested.
- Treating encryption as authorization or as a substitute for access control.
- Copying tokens into logs, traces, error messages, or analytics.
- Backups and replicas spreading ciphertext beyond the database threat model.

## References

- [Feature catalogue](../../../features.txt)
- [ADR-0004: PostgreSQL database](../../ADR/0004-use-postgresql-for-database.md)
- [SEC-GDPR](SEC-GDPR.md)
- [SYS-BACKUP](SYS-BACKUP.md)
- [SYS-SECRETS](SYS-SECRETS.md)
