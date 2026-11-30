# ENG-ADR - Architecture decision records

- **Status**: Accepted as planned
- **Date**: 2026-11-25

> "Leave the reasons behind important architecture choices, not a novel."

## Added Features

- A versioned architecture decision record for each significant technical choice.
- Each record contains context, real alternatives, the decision, and accepted consequences.
- A comparative study linked from the record where the choice was evaluated against alternatives.
- At least three committed records, including one about the workflow engine.
- Dated records with an explicit status; superseded records link to their replacement.
- One indexed catalogue in [`docs/ADR/README.md`](../../ADR/README.md).

## Record Policy

ADRs live in `docs/ADR/` and follow the conventions already recorded there.

- Use the next available four-digit number and a descriptive filename.
- Record status, date, context, decision, rationale, alternatives, consequences, and outstanding work.
- Reject alternatives for this project's reasons, not as universal claims.
- Link a comparative study when the decision benefits from a broader comparison.
- Add a new record rather than rewriting history; mark the old record superseded with a link.
- Keep each record short enough to defend in a review; link supporting material instead of pasting it.

The four committed records already exceed the minimum count:

- [ADR-0001: Rust backend](../../ADR/0001-use-rust-for-backend.md)
- [ADR-0002: React with TypeScript web frontend](../../ADR/0002-use-react-with-typescript-for-web-frontend.md)
- [ADR-0003: Flutter Android application](../../ADR/0003-use-flutter-for-android.md)
- [ADR-0004: PostgreSQL database](../../ADR/0004-use-postgresql-for-database.md)

The mandatory gap is the workflow-engine record; add it under the next available number. Add further records only when a decision would otherwise lose its reasoning, for example async execution ([ENG-ASYNC](ENG-ASYNC.md)), orchestration ([SYS-K8S](SYS-K8S.md)), release automation ([SYS-RELEASE](SYS-RELEASE.md)), encryption at rest ([SEC-CRYPTO](SEC-CRYPTO.md)), or backups ([SYS-BACKUP](SYS-BACKUP.md)).

## Done When

- At least three significant ADRs are committed, one of them about the workflow engine, and each explains why it deserved a record.
- Each record gives context, real alternatives, a decision, and accepted consequences.
- Rejected alternatives are rejected for this project, not declared universally bad.
- Records are dated and carry a status; superseded decisions point to their replacement.
- Any group member can explain what the product would look like under a rejected option chosen by the evaluator.
- The ADR index links every record and its supporting comparative study.

## Risks

- Improper application of a decision after its context changes.
- Records that restate a choice without real alternatives or consequences.
- An ADR that no group member can defend.
- Superseded records left dangling or edited in place instead of linked.
- Documentation drift between an accepted ADR and the implementation.

## References

- [Feature catalogue](../../../features.txt)
- [ADR index and conventions](../../ADR/README.md)
- [ADR-0001: Rust backend](../../ADR/0001-use-rust-for-backend.md)
- [ADR-0004: PostgreSQL database](../../ADR/0004-use-postgresql-for-database.md)
- [ENG-ASYNC](ENG-ASYNC.md)
- [SEC-CRYPTO](SEC-CRYPTO.md)
- [SYS-BACKUP](SYS-BACKUP.md)
- [SYS-K8S](SYS-K8S.md)
- [SYS-RELEASE](SYS-RELEASE.md)
