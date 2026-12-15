# Workflow Architecture and Data Structures

- **Status**: Accepted
- **Date**: 2026-12-07
- **Scope**: Workflow model, node types, data flow between nodes, save-time validation, execution and failure semantics, hooks, persistence model and server architecture

This document is the baseline for implementing workflows on the backend. It builds on:

- [ADR-0001: Rust backend](./0001-use-rust-for-backend.md)
- [ADR-0004: PostgreSQL database](./0004-use-postgresql-for-database.md) (JSONB used selectively; §6 explains why)
- [ENG-ASYNC](../feature%20plans/Phase-1/ENG-ASYNC.md): **confirmed, implemented later**. §8 describes how it plugs in.
- [SEC-CRYPTO](../feature%20plans/Phase-1/SEC-CRYPTO.md): delegated tokens are encrypted at the application level.
- [SYS-K8S](../feature%20plans/Phase-1/SYS-K8S.md): several replicas must be able to run safely side by side.

Choices that the subject leaves to the group are marked **Decision**.

> **Revision (2026-12-15):** the implementation differs from §8.1 and §8.2: the
> backend is one Cargo package rather than a workspace, and a single runner task
> does both scheduling and execution, without `ROLES`. See
> [Differences from ADR-0005](../architecture.md#8-differences-from-adr-0005).

---

## 1. Vocabulary

| Term           | Meaning                                                                                                                          |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| **Service**    | A third-party platform declared by the server (Gmail, GitHub, Discord…).                                                         |
| **Connection** | A user's authorized link to a service: delegated credentials, encrypted at rest.                                                 |
| **Action**     | An event type a service can produce (`gmail.email_received`). Detected by a **hook**.                                            |
| **Reaction**   | A task the server performs in a service (`discord.send_message`).                                                                |
| **Node**       | One element of a workflow: `trigger`, `reaction` or `condition`.                                                                 |
| **Sequence**   | An ordered list of reactions, optionally ended by one condition. The workflow body and each branch of a condition are sequences. |
| **Workflow**   | A user-owned automation that can be enabled or disabled. It has one or more immutable **versions**.                              |
| **Event**      | One detected occurrence of an action, identified by a stable **event key**.                                                      |
| **Run**        | One execution of a workflow version, caused by one event. Made of **step** records.                                              |
| **AREA**       | The smallest workflow: one trigger and one reaction.                                                                             |

---

## 2. Workflow shape

### 2.1 Decision: any number of conditions, nested; branches never merge

The subject's common base (Workflows section) sets these bounds: "the normal chain is linear; a condition has two successors; there is at most one condition and conditions are not nested; branches terminate the workflow and do not merge".

**Decision**: we keep every bound except "at most one condition and conditions are not nested". Limiting users to a single check is an arbitrary restriction: a real automation often needs a second check that depends on the first (an invoice → is it above a threshold?). So:

- a condition may appear inside a branch of another condition, at any depth and any number of times;
- **branches still terminate and never merge**: nothing runs after a condition in the sequence that contains it;
- the common-base cases (no condition, exactly one condition) remain valid workflows.

The workflow is therefore a **decision tree**: each path from the root to a leaf is a linear chain, and every leaf ends the workflow.

```mermaid
graph LR
    T([trigger]) --> R1[reaction] --> C1{condition}
    C1 -- then --> A1[reaction] --> C2{condition}
    C2 -- then --> A2[reaction]
    C2 -- else --> A3[reaction]
    C1 -- else --> B1[reaction]
```

```text
Workflow
├─ trigger : TriggerNode            exactly 1
└─ body    : Sequence

Sequence
├─ steps   : ReactionNode[]         0..n, run in order
└─ branch? : ConditionNode          0..1, always last in its sequence

ConditionNode
├─ predicate
├─ then    : Sequence               (recursive)
└─ else    : Sequence               (recursive)
```

A condition can only be the last element of its sequence, so two conditions can never stand side by side in the same sequence. A second condition is always nested inside a branch of the first. Independent checks that should both apply ("if A do X; and separately, if B do Y") require duplicating reactions across branches. This is the documented cost of keeping "branches never merge".

### 2.2 Decision: a recursive structured document, not a generic graph

The definition is a recursive structure, not a list of nodes and edges. "Merge" and "cycle" **cannot be expressed**, so no code is needed to detect them. Unknown fields are rejected when the JSON is read.

| Alternative                                         | Why not                                                                                                                                                                              |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Generic graph (nodes + edges)                       | Lets users express many invalid workflows, which then need a graph validator (no merge, no cycle, single entry, reachability). Only useful for a canvas builder.                     |
| Flat list + `parent` field                          | Tree constraints still have to be checked by code, and the walk order is implicit.                                                                                                   |
| Blocks that rejoin (if/else followed by more steps) | Allows independent checks one after another without duplication, but breaks "branches terminate the workflow" and makes references to nodes inside a branch conditional. Not chosen. |

**Consequences**:

- Neither the number of reactions nor the number of conditions has a structural cap; four reactions is not a structural maximum.
- Two configurable resource limits protect the server and are enforced by the validator, not the schema: `WORKFLOW_MAX_NODES` (default 50) and `WORKFLOW_MAX_DEPTH` (maximum condition nesting, default 8). The depth limit also bounds recursion in the validator and the executor.
- Allowing branches to rejoin later would require a new `schema_version` and a migration of stored definitions.

### 2.3 Node identity

**Decision**: the trigger's id is always `trigger`. Every other node gets `node_<n>` from a counter stored on the workflow (`workflows.next_node_seq`). The id is assigned when the node is created and **never changes, even if the node is moved**, so moving a step never silently rewires a `{{ node_2.x }}` reference. Ids match `^[a-z][a-z0-9_]{0,31}$` and are unique within a definition.

**Known limitation: the builder assigns ids.** No route hands out ids from `next_node_seq` (`WorkflowStore::allocate_node_ids` exists but nothing calls it), and a workflow that was never saved has no counter yet. The builder therefore numbers nodes itself, and the server only checks that ids are well-formed and unique within the definition. The builder must keep a counter for the editing session and **never reuse an id within it**: if `node_3` is deleted and a new node gets `node_3` again, a leftover `{{ node_3.x }}` silently points to the new node, and validation does not catch it when the new node has an output with the same key.

Reuse across sessions is harmless: save-time validation rejects references to nodes that do not exist, so a stored definition never refers to a deleted node. The only effect is cosmetic: in run history, `node_3` of an old version can be a different step from `node_3` of the current one (each run records its `workflow_version_id`).

If this needs fixing later, no new route is required: on save, raise `next_node_seq` above the highest `node_<n>` in the definition and return it from `GET /workflows/{id}`, so the builder starts its counter there.

### 2.4 Decision: minimum content and empty branches

A sequence is **effective** when it contains at least one reaction, at any depth.

| Case                                        | Valid | Rationale                                                                                        |
| ------------------------------------------- | ----- | ------------------------------------------------------------------------------------------------ |
| Trigger only                                | ❌    | Does nothing.                                                                                    |
| Trigger + 1 reaction (AREA)                 | ✅    | Required by the subject.                                                                         |
| Condition directly after trigger            | ✅    | The common "filter" use case.                                                                    |
| Condition directly at the start of a branch | ✅    | A nested check with no reaction before it.                                                       |
| One branch not effective (empty)            | ✅    | Means "do nothing in that case".                                                                 |
| Neither branch of a condition effective     | ❌    | The condition has no effect: a builder mistake. Checked for **every** condition, at every depth. |
| Body not effective (no reaction anywhere)   | ❌    | Same as trigger only.                                                                            |

---

## 3. Catalogue: what node types declare

The catalogue is **code**. Each connector registers descriptors in a `Registry` at startup, and that one registry serves discovery (`GET /catalogue`), save-time validation and execution. What clients are offered is therefore always what the server can execute.

Each action and reaction declares:

- `id`, `service`, `version`, and a localized `description` (`en`, `fr`; this also covers internationalization of discovered content);
- `params[]`: `key`, `type`, `required`, `templatable` (`false` means the value must be a literal, e.g. an enum or an ID picked from a list), a localized `label`, and `options` for enums;
- `outputs[]`: `key`, `type`, `always` (`true` means the key is guaranteed present on success), and a localized `label`;
- for actions only, `hook`: `poll` (with a default interval) or `webhook`.

The condition node always publishes `result` (boolean) and `branch` (`"then"` | `"else"`).

Value types: `string`, `text`, `number`, `boolean`, `datetime`, `url`, `email`, `enum`.

**Decision**: v1 has no list or object values. A connector flattens what it needs instead (`attachment_count`, `first_attachment_id`).

**Versioning**: the catalogue carries a `catalogue_version`, and each action and reaction has an integer `version`. A breaking change to params or outputs (rename, removal, type change) bumps the version. The old version stays executable until no stored definition uses it.

```jsonc
{
  "catalogue_version": "2026-12-07.1",
  "services": [
    {
      "id": "gmail",
      "name": { "en": "Gmail", "fr": "Gmail" },
      "auth": {
        "kind": "oauth2",
        "provider": "google",
        "scopes": ["gmail.readonly", "gmail.send"],
      },
      "actions": [
        {
          "id": "gmail.email_received",
          "version": 1,
          "hook": { "kind": "poll", "default_interval_s": 60 },
          "description": {
            "en": "A new email arrives",
            "fr": "Un nouvel e-mail arrive",
          },
          "params": [],
          "outputs": [
            { "key": "message_id", "type": "string", "always": true },
            { "key": "from", "type": "email", "always": true },
            { "key": "subject", "type": "string", "always": true },
            { "key": "body_text", "type": "text", "always": false },
            { "key": "received_at", "type": "datetime", "always": true },
            { "key": "has_attachments", "type": "boolean", "always": true },
          ],
        },
      ],
      "reactions": [
        /* same shape */
      ],
    },
  ],
}
```

---

## 4. Data between nodes

### 4.1 Syntax and substitution

- A reference is `{{ <node_id>.<key> }}`; whitespace inside the braces is optional. There are no filters, expressions, function calls or indexing.
- **Decision**: templates are handled by a **small hand-written parser** that splits text into literal parts and references. We do not use a template engine (Tera, Handlebars, MiniJinja): they have conditionals, loops and filters, which means evaluating user-supplied code, and the subject forbids it. Substitution is a single pass: a substituted value is never parsed again, so a value that itself contains `{{ … }}` stays plain text.
- **A param that is exactly one reference** (`"{{ trigger.row_index }}"`) keeps the value's type, so it can fill `number`, `boolean` and `datetime` params.
- **References mixed with text** are only allowed in `string`, `text`, `url` and `email` params. Values are converted to text: numbers in decimal form, booleans as `true` / `false`, datetimes as RFC 3339.
- Any `{{` that is not a valid reference is rejected when the workflow is saved. Writing a literal `{{` is not supported in v1, which is a documented limitation.

### 4.2 Which nodes a reference may point to (checked at save)

A reference may only point to a node that **always runs before** the referencing node. In a tree, these are exactly the nodes met on the path from the root down to the referencing node:

- `trigger`;
- every reaction placed earlier in the same sequence;
- for each enclosing condition (at every level up to the root): that condition itself, and every reaction of the sequence that contains it.

Nodes in the other branch of any enclosing condition, and nodes inside nested branches below, are never visible.

Example, with the tree of §2.1:

| Referencing node | May reference                     | May not reference      |
| ---------------- | --------------------------------- | ---------------------- |
| `C1` (condition) | `trigger`, `R1`                   | everything else        |
| `A1`             | `trigger`, `R1`, `C1`             | `B1`, `C2`, `A2`, `A3` |
| `A2`             | `trigger`, `R1`, `C1`, `A1`, `C2` | `B1`, `A3`             |
| `B1`             | `trigger`, `R1`, `C1`             | `A1`, `C2`, `A2`, `A3` |

The validator implements this as a scope that grows while it walks down the tree and is copied when it enters a branch, so each branch only sees what its own path added.

The key must also be one of the declared outputs of the referenced node's type, and the output type must be compatible with the param it fills.

### 4.3 Decision: missing values at runtime

An absent key and a `null` value are treated the same way.

| Situation                                                        | Behavior                                                                                    |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| Referenced node did not succeed                                  | Cannot happen: runs stop at the first failure, and §4.2 only allows nodes that already ran. |
| `always: true` output missing                                    | Step **fails** with `missing_value` (connector bug).                                        |
| `always: false` output missing, used inside text                 | Replaced by `""`.                                                                           |
| `always: false` output missing, whole value of an optional param | The param is left out of the call.                                                          |
| `always: false` output missing, whole value of a required param  | Step **fails** with `missing_value`.                                                        |

The builder warns when an `always: false` output is used as the whole value of a required param.

### 4.4 Condition predicate

The predicate is structured data, never an expression string.

```text
predicate = all[clause, …] | any[clause, …]      one level, at least 1 clause
clause    = { left: ref | literal, op, right?: ref | literal }
```

| Operators                                              | Operand types                  |
| ------------------------------------------------------ | ------------------------------ |
| `equals`, `not_equals`                                 | any, both sides the same type  |
| `contains`, `not_contains`, `starts_with`, `ends_with` | string types; case-insensitive |
| `gt`, `gte`, `lt`, `lte`                               | `number`, `datetime`           |
| `is_empty`, `is_not_empty`                             | any; `right` must be absent    |

**Missing operand**: treated as `null`. `is_empty(null)` is true, and every positive operator returns `false` on `null`. Negated operators are defined as `not` of their positive operator, so `not_equals(null, "x")` is `true`.

There is no regex operator in v1. Rust's `regex` crate runs in linear time, so one could be added safely later.

---

## 5. Save-time validation

Create, update and the dry-run endpoint `POST /workflows/validate` (used by the builder for live feedback) all run the same validator. It returns **all** errors at once, each with a JSON Pointer so the builder can highlight the field. The HTTP status is 422, and the format is part of the OpenAPI contract.

```json
{
  "errors": [
    {
      "code": "unknown_output",
      "path": "/branch/then/1/params/values",
      "message": "node_2 does not publish 'file_link'"
    }
  ]
}
```

| Code                                                                       | Rule                                                                                                         |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `invalid_shape`                                                            | JSON does not match the structure (unknown field, condition placed before a reaction in the same sequence…). |
| `unsupported_schema_version`                                               | Unknown `schema_version`.                                                                                    |
| `no_reaction`, `empty_condition`                                           | §2.4.                                                                                                        |
| `invalid_node_id`, `duplicate_node_id`                                     | §2.3.                                                                                                        |
| `too_many_nodes`, `too_deep`                                               | Above `WORKFLOW_MAX_NODES`, or condition nesting above `WORKFLOW_MAX_DEPTH`.                                 |
| `unknown_action`, `unknown_reaction`                                       | Not in the catalogue, or the version was removed.                                                            |
| `missing_param`, `unknown_param`, `invalid_param`                          | Does not match the declared params.                                                                          |
| `not_templatable`, `invalid_template`                                      | §3, §4.1.                                                                                                    |
| `unknown_node`, `unreachable_reference`, `unknown_output`, `type_mismatch` | §4.2.                                                                                                        |
| `invalid_predicate`                                                        | Operator not allowed for the operand types, or `right` present when it must be absent (or the reverse).      |
| `invalid_connection`                                                       | The connection is missing, belongs to another user or service, or lacks a required scope.                    |

**Decision: parse, don't validate.** The validator does not answer "valid or not": it turns a `WorkflowDefinition` into a `CompiledWorkflow`, with templates parsed and references resolved. The executor only accepts a `CompiledWorkflow`, so it can never receive an unchecked definition.

---

## 6. Persistence model

```mermaid
erDiagram
    users ||--o{ connections : owns
    users ||--o{ workflows : owns
    workflows ||--|{ workflow_versions : "has (immutable)"
    workflows ||--o| trigger_state : arms
    workflows ||--o{ trigger_events : records
    trigger_events ||--o| runs : causes
    workflow_versions ||--o{ runs : "pinned by"
    runs ||--o{ run_steps : contains
```

`users` and external identities belong to the authentication design (local + OIDC) and are only referenced here.

```sql
CREATE TABLE connections (
  id               UUID PRIMARY KEY,
  user_id          UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  service_id       TEXT NOT NULL,
  external_account TEXT NOT NULL,           -- account shown to the user (e.g. Google email)
  scopes           TEXT[] NOT NULL,
  access_token     BYTEA NOT NULL,          -- AEAD blob: key_id | nonce | ciphertext | tag (SEC-CRYPTO)
  refresh_token    BYTEA,
  expires_at       TIMESTAMPTZ,
  status           TEXT NOT NULL DEFAULT 'active'
                   CHECK (status IN ('active', 'needs_reauth', 'revoked')),
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (user_id, service_id, external_account)
);

CREATE TABLE workflows (
  id                 UUID PRIMARY KEY,
  user_id            UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name               TEXT NOT NULL,
  enabled            BOOLEAN NOT NULL DEFAULT false,
  current_version_id UUID,
  next_node_seq      INTEGER NOT NULL DEFAULT 1,
  created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE workflow_versions (
  id          UUID PRIMARY KEY,
  workflow_id UUID NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
  version     INTEGER NOT NULL,
  definition  JSONB NOT NULL,               -- WorkflowDefinition, validated before insert
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (workflow_id, version)
);
ALTER TABLE workflows
  ADD FOREIGN KEY (current_version_id) REFERENCES workflow_versions(id);

-- One per workflow, copied from the current version so the scheduler can query it.
CREATE TABLE trigger_state (
  workflow_id        UUID PRIMARY KEY REFERENCES workflows(id) ON DELETE CASCADE,
  action_id          TEXT NOT NULL,
  connection_id      UUID REFERENCES connections(id) ON DELETE SET NULL,
  params             JSONB NOT NULL,
  status             TEXT NOT NULL CHECK (status IN ('active', 'paused', 'disabled')),
  cursor             JSONB,                 -- opaque, owned by the connector
  next_poll_at       TIMESTAMPTZ,
  locked_until       TIMESTAMPTZ,           -- held while a scheduler polls this trigger
  consecutive_errors INTEGER NOT NULL DEFAULT 0,
  last_error         TEXT,
  webhook            JSONB                  -- { registration_id, secret_hash } for webhook actions
);
CREATE INDEX trigger_due ON trigger_state (next_poll_at) WHERE status = 'active';

CREATE TABLE trigger_events (
  id          UUID PRIMARY KEY,
  workflow_id UUID NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
  event_key   TEXT NOT NULL,
  payload     JSONB NOT NULL,
  occurred_at TIMESTAMPTZ NOT NULL,
  detected_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (workflow_id, event_key)           -- deduplication guarantee
);

CREATE TABLE runs (
  id                  UUID PRIMARY KEY,
  workflow_id         UUID NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
  workflow_version_id UUID NOT NULL REFERENCES workflow_versions(id),
  event_id            UUID NOT NULL UNIQUE REFERENCES trigger_events(id) ON DELETE CASCADE,
  status              TEXT NOT NULL CHECK (status IN ('queued', 'running', 'succeeded', 'failed')),
  error_code          TEXT,
  locked_until        TIMESTAMPTZ,          -- executor hold; removed once apalis manages it (§8)
  created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
  started_at          TIMESTAMPTZ,
  finished_at         TIMESTAMPTZ
);
CREATE INDEX runs_pending     ON runs (created_at) WHERE status IN ('queued', 'running');
CREATE INDEX runs_by_workflow ON runs (workflow_id, created_at DESC);

CREATE TABLE run_steps (
  run_id      UUID NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
  node_id     TEXT NOT NULL,
  seq         INTEGER NOT NULL,             -- execution order, for display
  status      TEXT NOT NULL
              CHECK (status IN ('pending', 'running', 'succeeded', 'failed', 'skipped')),
  attempt     INTEGER NOT NULL DEFAULT 0,
  input       JSONB,                        -- resolved params, secrets removed
  output      JSONB,
  error       JSONB,                        -- { code, message, retryable }
  started_at  TIMESTAMPTZ,
  finished_at TIMESTAMPTZ,
  PRIMARY KEY (run_id, node_id)
);
```

### 6.1 Decision: relational where we query, a document where we don't

Everything that is queried, or that has to enforce a guarantee, is a relational column with a constraint: ownership, enabled state, due triggers, deduplication, one run per event, run history.

The **workflow definition is the only document (JSONB)**, because it is an aggregate: it is always read, validated and written as a whole and never queried node by node. The parts the scheduler needs to query (trigger action, connection, cursor, next poll time) are copied into `trigger_state` on save. Normalized `nodes` / `edges` tables would mean rewriting many rows on every save, and code would still have to rebuild the tree to validate it.

### 6.2 Decision: immutable versions

Every save inserts a new `workflow_versions` row. A run is pinned to the version that was current when its event was detected. As a result:

- the step history of a run always matches the definition it actually executed;
- a run interrupted by a crash resumes on the same definition;
- rollback and template sharing become cheap later.

### 6.3 Retention

Event payloads and step inputs and outputs can contain personal data, such as email content. They are deleted after a configurable retention period (default 30 days). Secrets are removed from `run_steps.input` before it is written.

---

## 7. Execution and failure semantics

### 7.1 Run lifecycle

```mermaid
stateDiagram-v2
    [*] --> queued: event + run inserted (same transaction)
    queued --> running: executor claims the run
    running --> succeeded: last node of the taken path succeeded
    running --> failed: a step failed after retries
    running --> running: executor crashed, hold expired, run resumed
    succeeded --> [*]
    failed --> [*]
```

Each step record moves through `pending → running → succeeded | failed | skipped`.

### 7.2 Decision: rules

1. **Walk order**: running a sequence means running its `steps` in order, then, if it ends with a condition, evaluating it (its `result` and `branch` are recorded as a step) and running the chosen branch's sequence the same way. The run ends when a sequence finishes without a condition. No step records are created for branches that were not taken, at any depth.
2. **Stop at the first failure**: when a step still fails after retries, the run is `failed` and the remaining steps on the path are `skipped`. Side effects already done in third-party services are **not undone** (they generally cannot be); the run history shows exactly what was done.
3. **Connector error classes**:
   - `Transient` (timeout, 5xx, 429): retried with exponential backoff and jitter, 3 attempts by default. A `Retry-After` header is honored.
   - `Permanent` (4xx, rejected input): not retried.
   - `AuthRevoked` (token refresh failed, or 401 after refresh): not retried. The connection becomes `needs_reauth` and the workflows using it are **paused**, not disabled, so the user is asked to reconnect.
   - `MissingValue` (§4.3): not retried.
4. **Timeouts**: every third-party call has a finite timeout per connector (default 15 s).
5. **Crash recovery**: when a run resumes, `succeeded` steps are not run again and their stored outputs are reloaded into the context. A step left in `running` has an **uncertain** outcome and is run again, so delivery is **at least once**. Each reaction receives `idempotency_key = "{run_id}:{node_id}"`, and connectors pass it to the third-party service when its API supports it. Connectors that cannot are listed as a known limitation.
6. **Disabling a workflow**: runs already in progress finish; new events are no longer recorded.
7. **Editing a workflow**: creates a new version; runs already in progress keep their version.

---

## 8. Server architecture

### 8.1 Decision: one binary, three roles, connected only through the database

```text
          ┌──────────── web / mobile ────────────┐           providers (GitHub…)
          ▼                                      ▼                  │ webhooks
   ┌─────────────┐                                                  ▼
   │  API role   │  axum + OpenAPI: auth, CRUD, validate, catalogue, /hooks/*
   └──────┬──────┘
          │ workflows/versions, trigger_state, (webhook) events + runs
          ▼
   ┌─────────────────────────── PostgreSQL ────────────────────────────┐
   │ connections · workflows · workflow_versions · trigger_state       │
   │ trigger_events · runs · run_steps                                 │
   └──────▲───────────────────────────────▲────────────────────────────┘
          │ claim due triggers            │ claim queued runs
          │ (SKIP LOCKED)                 │ (SKIP LOCKED; apalis later)
   ┌──────┴──────┐                  ┌─────┴───────┐
   │  Scheduler  │── event + run ──▶│  Executor   │── calls ──▶ third-party APIs
   │   (hooks)   │  same transaction│   (steps)   │
   └─────────────┘                  └─────────────┘
        both use: Registry (catalogue + connectors), Vault (token decryption and refresh)
```

The server is one binary. The roles are tokio tasks, chosen with `ROLES=api,scheduler,executor` (default: all three).

- **Now**: one container runs every role, which keeps Docker Compose simple.
- **Later** (ENG-ASYNC, SYS-K8S): the same image is deployed several times with different `ROLES`, scaled independently.

The roles never call each other; they only share the database. Each role can therefore crash, restart or scale on its own, and the queue can be replaced without touching the other roles.

### 8.2 Code layout (Cargo workspace)

| Crate        | Contains                                                                                                                 | Depends on                     |
| ------------ | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------ |
| `domain`     | Definition and compiled types, template parser, predicate evaluator, validator. **Pure code: no IO, no async, no sqlx.** | —                              |
| `catalogue`  | Descriptors, connector traits, `Registry`, `ConnectorError`                                                              | `domain`                       |
| `connectors` | One module per service (`gmail`, `github`, `discord`…)                                                                   | `catalogue`                    |
| `store`      | sqlx repositories, migrations                                                                                            | `domain`                       |
| `engine`     | `Scheduler`, `Executor`, `Vault`, `RunQueue`                                                                             | `domain`, `catalogue`, `store` |
| `api`        | axum routes, DTOs, OpenAPI (utoipa)                                                                                      | `domain`, `catalogue`, `store` |
| `server`     | Binary: configuration, wiring, role selection                                                                            | all                            |

- The business rules (validation, templates, conditions) are unit-tested without a database or network.
- Adding a service means adding one module in `connectors` and one registration line. HOWTOCONTRIBUTE.md documents exactly that.
- The crate dependencies enforce the subject's requirement that "business logic is isolated behind abstractions".

### 8.3 Flows

**Save** (`POST /workflows`, `PUT /workflows/{id}`), in one transaction:

1. Read the JSON into a `WorkflowDefinition`, then compile it against the `Registry` and the user's connections. On failure, return 422 with every error.
2. Insert a `workflow_versions` row and update `current_version_id`.
3. Update `trigger_state` from the new version. If the trigger changed while the workflow is enabled, set the trigger up again (see Enable).

**Enable** (`PATCH /workflows/{id}` `{ "enabled": true }`):

1. Compile the current version again against the user's connections: a connection may have been revoked since it was saved. On failure, return 422.
2. In one transaction, if the current version is still the one compiled (409 otherwise): `trigger_state.status = 'active'`, `cursor = NULL`, `next_poll_at = now()`, `workflows.enabled = true`.
3. The scheduler sees a `NULL` cursor and calls `init_cursor()` (or `subscribe()` for a webhook action) before its first poll. That network call needs the connection's credentials, which only the scheduler decrypts and refreshes, so it does not happen in the request.

Enabling a workflow that is already enabled with an active trigger changes nothing. If its trigger is `paused` (after `AuthRevoked`), enabling arms it again.

**Save while enabled**: if the trigger (action, connection or params) changed, the cursor is set to `NULL` and `next_poll_at = now()`, so the new trigger starts from "now" in the same way.

**Decision**: events that happened while a workflow was disabled are **ignored**, because the cursor starts at "now". Re-enabling a workflow never replays a backlog.

**Disable**: set `trigger_state.status = 'disabled'` and `enabled = false`, and call `unsubscribe()` for webhook actions.

**Scheduler loop** (every few seconds):

```sql
UPDATE trigger_state SET locked_until = now() + interval '2 minutes'
 WHERE workflow_id IN (
   SELECT workflow_id FROM trigger_state
    WHERE status = 'active' AND next_poll_at <= now()
      AND (locked_until IS NULL OR locked_until < now())
    ORDER BY next_poll_at LIMIT $1
    FOR UPDATE SKIP LOCKED)
RETURNING *;
```

For each claimed trigger, call `poll()` outside any transaction. Then, in **one transaction**:

```sql
INSERT INTO trigger_events (id, workflow_id, event_key, payload, occurred_at)
VALUES ($1, $2, $3, $4, $5)
ON CONFLICT (workflow_id, event_key) DO NOTHING
RETURNING id;
-- for each returned id: INSERT INTO runs (…, status = 'queued', workflow_version_id = current)
-- then: store the new cursor, next_poll_at = now() + interval + jitter, locked_until = NULL
```

On error, increment `consecutive_errors` and increase the delay (exponential backoff, capped). On `AuthRevoked`, set the connection to `needs_reauth` and the trigger to `paused`.

**Webhook intake** (`POST /hooks/{workflow_id}/{secret}`): `parse()` checks the provider signature (GitHub HMAC, for example), then the events go through the same "record event and create run" transaction.

**Executor loop**:

```sql
UPDATE runs
   SET status = 'running', locked_until = now() + interval '5 minutes',
       started_at = coalesce(started_at, now())
 WHERE id = (
   SELECT id FROM runs
    WHERE status = 'queued' OR (status = 'running' AND locked_until < now())
    ORDER BY created_at LIMIT 1
    FOR UPDATE SKIP LOCKED)
RETURNING *;
```

1. Load the pinned version and compile it.
2. Load the existing `run_steps` and rebuild the run context from the trigger payload plus the outputs of steps that already succeeded.
3. Walk the nodes (§7.2), skipping steps that already succeeded. For each node:
   - mark it `running` and increment `attempt`;
   - resolve its params, get credentials from the Vault, and call the connector with its timeout;
   - record `succeeded` with its output, retry on `Transient`, or record `failed` and mark the remaining steps `skipped`.
4. Set the run's final `status` and `finished_at`.

### 8.4 Hooks: identifying events

Each connector returns a stable `event_key` for every occurrence, normally the provider's own ID. There are two protections against duplicates:

1. **Cursor**, for efficiency: each poll only asks for new items.
2. **`UNIQUE (workflow_id, event_key)`**, for correctness: overlapping polls, webhook redeliveries, or a crash between recording events and saving the cursor can never produce a second run. The constraint is per workflow, so two workflows watching the same mailbox each get their own run.

| Action                                          | Event key                                                                                                         |
| ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `gmail.email_received`                          | Gmail message ID                                                                                                  |
| `github.push`                                   | `X-GitHub-Delivery` (webhook), or `ref` + head commit SHA (poll)                                                  |
| `gdrive.file_created`, `gdocs.document_created` | File ID                                                                                                           |
| `gcalendar.event_created`                       | Event ID                                                                                                          |
| `gforms.response_submitted`                     | Response ID                                                                                                       |
| `youtube.video_published`                       | Video ID                                                                                                          |
| `gsheets.row_added`                             | `{sheet_id}:{row_number}`. **Weak**: Sheets has no row IDs, so deleting rows can cause duplicates or missed rows. |

`trigger_events` rows older than the retention period are deleted. The cursor already keeps old items from coming back.

### 8.5 ENG-ASYNC: where it plugs in later

ENG-ASYNC is confirmed but not implemented yet. The only part it changes is **how executors receive queued runs**, and that part sits behind one trait:

```rust
#[async_trait]
pub trait RunQueue: Send + Sync {
    /// Called in the same transaction that inserts the run.
    async fn enqueue(&self, tx: &mut PgTransaction<'_>, run: RunId) -> Result<()>;
    async fn next(&self) -> Result<Option<RunLease>>;
    async fn complete(&self, lease: RunLease) -> Result<()>;
}
```

| Implementation        | `enqueue`                                               | `next`                                            |
| --------------------- | ------------------------------------------------------- | ------------------------------------------------- |
| `TableQueue` (now)    | Does nothing: the `runs` row is the queue entry         | The claim query from §8.3                         |
| `ApalisQueue` (later) | Pushes an `apalis-postgres` job in the same transaction | The apalis worker; `runs.locked_until` is dropped |

Scheduler, executor, schema and API stay the same. What remains for ENG-ASYNC itself: separate executor deployments, concurrency set by configuration, a dead-letter path, and the evidence its acceptance criteria require.

---

## 9. Data structures (Rust)

### 9.1 Identifiers and values (`domain`)

```rust
pub struct UserId(Uuid);       pub struct WorkflowId(Uuid);  pub struct VersionId(Uuid);
pub struct RunId(Uuid);        pub struct ConnectionId(Uuid);

pub struct NodeId(String);     // "trigger" | "node_<n>", checked on construction
pub struct ServiceId(String);  // "gmail"
pub struct ActionId(String);   // "gmail.email_received"
pub struct ReactionId(String); // "discord.send_message"

pub enum ValueType { String, Text, Number, Boolean, DateTime, Url, Email, Enum }

pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    DateTime(DateTime<Utc>),
}
pub type Outputs = BTreeMap<String, Value>;
```

### 9.2 Definition: stored as JSONB and sent by the builder (`domain`)

```rust
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowDefinition {
    pub schema_version: u32,
    pub trigger: TriggerNode,
    pub body: Sequence,
}

/// Reactions in order, optionally ended by one condition.
pub struct Sequence {
    #[serde(default)]
    pub steps: Vec<ReactionNode>,
    #[serde(default)]
    pub branch: Option<Box<ConditionNode>>, // Box: the type is recursive
}

pub struct TriggerNode {
    pub action: ActionId,
    pub connection_id: Option<ConnectionId>,
    pub params: BTreeMap<String, serde_json::Value>,
}

pub struct ReactionNode {
    pub id: NodeId,
    pub reaction: ReactionId,
    pub connection_id: Option<ConnectionId>,
    pub params: BTreeMap<String, serde_json::Value>, // strings may contain {{ refs }}
}

pub struct ConditionNode {
    pub id: NodeId,
    pub predicate: Predicate,
    pub then: Sequence,
    #[serde(rename = "else")]
    pub otherwise: Sequence,
}

pub enum Predicate { All(Vec<Clause>), Any(Vec<Clause>) }
pub struct Clause { pub left: Operand, pub op: Operator, pub right: Option<Operand> }
pub enum Operand { Ref(KeyPath), Literal(serde_json::Value) }
pub enum Operator {
    Equals, NotEquals, Contains, NotContains, StartsWith, EndsWith,
    Gt, Gte, Lt, Lte, IsEmpty, IsNotEmpty,
}
pub struct KeyPath { pub node: NodeId, pub key: String }
```

### 9.3 Compiled workflow: produced by the validator, run by the executor (`domain`)

```rust
pub fn compile(
    def: &WorkflowDefinition,
    catalogue: &dyn CatalogueView,
    connections: &[ConnectionSummary],
) -> Result<CompiledWorkflow, Vec<ValidationError>>;

pub struct CompiledWorkflow {
    pub trigger: CompiledTrigger,
    pub body: CompiledSequence,
}

pub struct CompiledSequence {
    pub steps: Vec<CompiledReaction>,
    pub branch: Option<Box<CompiledCondition>>,
}

pub struct CompiledCondition {
    pub id: NodeId,
    pub predicate: CompiledPredicate, // operands resolved to KeyPath or typed Value
    pub then: CompiledSequence,
    pub otherwise: CompiledSequence,
}

pub struct CompiledReaction {
    pub id: NodeId,
    pub reaction: ReactionId,
    pub connection_id: Option<ConnectionId>,
    pub params: BTreeMap<String, ParamInput>,
}

pub enum ParamInput {
    Literal(Value),
    WholeRef(KeyPath),   // keeps the referenced value's type
    Template(Template),  // text with references inside
}
pub struct Template(Vec<Segment>);
pub enum Segment { Text(String), Ref(KeyPath) }

pub struct ValidationError {
    pub code: ErrorCode, // UnknownOutput, EmptyCondition, …
    pub path: String,    // JSON Pointer, e.g. "/branch/then/1/params/body"
    pub message: String,
}
```

The stored definition is compiled again at the start of every run. This is cheap and avoids keeping two copies of the same data in the database.

`CatalogueView` is a read-only trait over the descriptors, so `domain` does not depend on `catalogue`.

### 9.4 Catalogue and connector contracts (`catalogue`)

```rust
pub struct ServiceDescriptor { pub id: ServiceId, pub name: I18n, pub auth: AuthKind }
pub enum AuthKind {
    None,
    OAuth2 { provider: &'static str, scopes: Vec<&'static str> },
    ApiKey,
}

pub struct ActionDescriptor {
    pub id: ActionId, pub service: ServiceId, pub version: u32, pub description: I18n,
    pub hook: HookKind, // Poll { default_interval: Duration } | Webhook
    pub params: Vec<ParamSpec>, pub outputs: Vec<OutputSpec>,
}
pub struct ReactionDescriptor {
    pub id: ReactionId, pub service: ServiceId, pub version: u32, pub description: I18n,
    pub params: Vec<ParamSpec>, pub outputs: Vec<OutputSpec>,
}
pub struct ParamSpec {
    pub key: String, pub ty: ValueType, pub required: bool, pub templatable: bool,
    pub label: I18n, pub options: Option<Vec<String>>,
}
pub struct OutputSpec { pub key: String, pub ty: ValueType, pub always: bool, pub label: I18n }
pub struct I18n(BTreeMap<&'static str, &'static str>); // "en", "fr"

#[async_trait]
pub trait Reaction: Send + Sync {
    fn descriptor(&self) -> &ReactionDescriptor;
    async fn execute(&self, ctx: &ExecCtx<'_>, params: ResolvedParams)
        -> Result<Outputs, ConnectorError>;
}

#[async_trait]
pub trait PollingAction: Send + Sync {
    fn descriptor(&self) -> &ActionDescriptor;
    /// Called when the trigger is enabled: returns a cursor meaning "now".
    async fn init_cursor(&self, ctx: &ExecCtx<'_>, params: &ResolvedParams)
        -> Result<Cursor, ConnectorError>;
    async fn poll(&self, ctx: &ExecCtx<'_>, params: &ResolvedParams, cursor: &Cursor)
        -> Result<PollResult, ConnectorError>;
}

#[async_trait]
pub trait WebhookAction: Send + Sync {
    fn descriptor(&self) -> &ActionDescriptor;
    async fn subscribe(&self, ctx: &ExecCtx<'_>, params: &ResolvedParams, callback: Url)
        -> Result<WebhookReg, ConnectorError>;
    async fn unsubscribe(&self, ctx: &ExecCtx<'_>, reg: &WebhookReg)
        -> Result<(), ConnectorError>;
    /// Verifies the provider signature, then extracts events.
    fn parse(&self, reg: &WebhookReg, req: &RawRequest) -> Result<Vec<Event>, ConnectorError>;
}

pub struct Event { pub key: String, pub occurred_at: DateTime<Utc>, pub payload: Outputs }
pub struct Cursor(serde_json::Value); // only the connector interprets it
pub struct PollResult { pub events: Vec<Event>, pub next: Cursor }

pub struct ExecCtx<'a> {
    pub credentials: Option<&'a Credentials>, // decrypted and refreshed by the Vault
    pub http: &'a reqwest::Client,            // with the connector's timeout
    pub idempotency_key: Option<String>,      // "{run_id}:{node_id}"
}

pub enum ConnectorError {
    Transient { message: String, retry_after: Option<Duration> },
    Permanent { message: String },
    AuthRevoked,
}

pub enum ActionImpl { Poll(Arc<dyn PollingAction>), Webhook(Arc<dyn WebhookAction>) }

pub struct Registry {
    services:  BTreeMap<ServiceId, ServiceDescriptor>,
    actions:   BTreeMap<ActionId, ActionImpl>,
    reactions: BTreeMap<ReactionId, Arc<dyn Reaction>>,
}
```

Connectors never access the database or the stored tokens, and never see other nodes. They receive resolved params and decrypted credentials, and return outputs.

### 9.5 Run-time structures (`engine`)

```rust
pub enum RunStatus  { Queued, Running, Succeeded, Failed }
pub enum StepStatus { Pending, Running, Succeeded, Failed, Skipped }

/// Trigger payload plus the outputs of every succeeded node, keyed by node id.
pub struct RunContext { values: BTreeMap<NodeId, Outputs> }

impl RunContext {
    /// Applies the missing-value rules of §4.3.
    pub fn resolve(&self, input: &ParamInput, spec: &ParamSpec)
        -> Result<Option<Value>, StepError>;
}

pub enum StepError {
    Connector(ConnectorError),
    MissingValue(KeyPath),
}
```

---

## 10. HTTP API summary

Every route is served under `/api/v1`, and so are the OpenAPI document (`/api/v1/openapi.json`) and Swagger UI (`/api/v1/docs`). The paths in this document are relative to that prefix: `GET /catalogue` is `GET /api/v1/catalogue`.

| Endpoint                                              | Client      | Purpose                                    |
| ----------------------------------------------------- | ----------- | ------------------------------------------ |
| `GET /catalogue`                                      | web, mobile | Service discovery (§3).                    |
| `GET /connections`, `POST`, `DELETE`, OAuth2 callback | web, mobile | Connect and disconnect services.           |
| `POST /workflows/validate`                            | web         | Live builder validation: 200 or 422 (§5).  |
| `POST /workflows`, `PUT /workflows/{id}`              | web         | Create a workflow, or save a new version.  |
| `GET /workflows`, `GET /workflows/{id}`               | web, mobile | List and detail.                           |
| `PATCH /workflows/{id}` `{ "enabled": bool }`         | web, mobile | Enable (sets up the trigger) or disable.   |
| `GET /workflows/{id}/runs`, `GET /runs/{id}`          | web, mobile | Run history with steps.                    |
| `POST /hooks/{workflow_id}/{secret}`                  | providers   | Webhook intake; not called by the clients. |

---

## 11. Builder (web)

**Decision (proposed)**: a vertical list of steps. A condition is a collapsible block containing two labelled, indented sub-lists ("If true" / "If false"), each of which can hold reactions and another condition. Side-by-side columns are avoided because they become unreadable after two levels of nesting.

- It maps one-to-one onto the tree in §2: each sub-list is a `Sequence`.
- Nested lists are the native HTML structure for a tree, so screen readers announce the nesting level for free.
- It is much easier to make WCAG AA compliant than a drag-and-drop canvas: keyboard reordering, a logical focus order, and list and heading structure for screen readers.
- An "insert data" picker only offers the outputs allowed by §4.2, so most reference errors cannot be made from the UI. The server still checks everything.

The mobile client lists workflows, enables and disables them, and shows run history. It never edits a definition.

---

## 12. Example: the four-reaction demo workflow

When an invoice email arrives, file it, log it and acknowledge it. Then, if it comes from a priority supplier, notify the team on Discord; otherwise do nothing more. This uses a nested condition.

```json
{
  "schema_version": 1,
  "trigger": {
    "action": "gmail.email_received",
    "connection_id": "<google>",
    "params": {}
  },
  "body": {
    "steps": [],
    "branch": {
      "id": "node_1",
      "predicate": {
        "all": [
          {
            "left": { "ref": "trigger.subject" },
            "op": "contains",
            "right": { "literal": "invoice" }
          },
          {
            "left": { "ref": "trigger.has_attachments" },
            "op": "equals",
            "right": { "literal": true }
          }
        ]
      },
      "then": {
        "steps": [
          {
            "id": "node_2",
            "reaction": "gdrive.upload_file",
            "connection_id": "<google>",
            "params": {
              "folder": "Invoices",
              "source_message_id": "{{ trigger.message_id }}"
            }
          },
          {
            "id": "node_3",
            "reaction": "gsheets.add_row",
            "connection_id": "<google>",
            "params": {
              "spreadsheet_id": "<sheet>",
              "values": "{{ trigger.received_at }};{{ trigger.from }};{{ node_2.file_url }}"
            }
          },
          {
            "id": "node_4",
            "reaction": "gmail.send_email",
            "connection_id": "<google>",
            "params": {
              "to": "{{ trigger.from }}",
              "subject": "Re: {{ trigger.subject }}",
              "body": "Thanks, your invoice has been received."
            }
          }
        ],
        "branch": {
          "id": "node_5",
          "predicate": {
            "any": [
              {
                "left": { "ref": "trigger.from" },
                "op": "ends_with",
                "right": { "literal": "@priority-supplier.com" }
              }
            ]
          },
          "then": {
            "steps": [
              {
                "id": "node_6",
                "reaction": "discord.send_message",
                "connection_id": "<discord>",
                "params": {
                  "channel_id": "<channel>",
                  "content": "Priority invoice from {{ trigger.from }}: {{ node_2.file_url }}"
                }
              }
            ]
          },
          "else": {}
        }
      },
      "else": {}
    }
  }
}
```

`"else": {}` is an empty sequence: `steps` and `branch` default to empty. The path taken for a priority invoice runs four reactions (`node_2`, `node_3`, `node_4`, `node_6`).

The MVP workflow (a trigger, two reactions and a condition) can be a smaller version of the same pattern, for example: GitHub push → `ref == refs/heads/main` → Discord message + Sheets log row.

---

## 13. Open questions

1. **Re-run from the failed step** in the UI: the data model already supports it. Do we want it?
2. **Poll intervals vs provider quotas** (Gmail, YouTube Data API): measure them in a proof of concept before committing to 60 s.
3. **`gsheets.row_added`**: keep it with its weak event key (§8.4), or replace it with a more robust action?
4. **Lists in outputs** (attachments, commits in a push): v1 flattens them. Revisit if a real use case needs them.
