DO $$
DECLARE
    user_id_type TEXT;
BEGIN
    SELECT data_type INTO user_id_type
      FROM information_schema.columns
     WHERE table_schema = current_schema()
       AND table_name = 'users'
       AND column_name = 'id';

    IF user_id_type IS NULL THEN
        RAISE EXCEPTION 'users.id is missing; apply the authentication schema before workflow migrations';
    ELSIF user_id_type <> 'integer' THEN
        RAISE EXCEPTION 'users.id must be INTEGER for the authentication schema, found %', user_id_type;
    END IF;
END $$;

CREATE TABLE connections (
    id               UUID PRIMARY KEY,
    user_id          INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    service_id       TEXT NOT NULL,
    external_account TEXT NOT NULL,
    scopes           TEXT[] NOT NULL,
    access_token     BYTEA NOT NULL,
    refresh_token    BYTEA,
    expires_at       TIMESTAMPTZ,
    status           TEXT NOT NULL DEFAULT 'active'
                     CHECK (status IN ('active', 'needs_reauth', 'revoked')),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (user_id, service_id, external_account)
);

CREATE TABLE workflows (
    id                 UUID PRIMARY KEY,
    user_id            INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name               TEXT NOT NULL,
    enabled            BOOLEAN NOT NULL DEFAULT false,
    current_version_id UUID,
    next_node_seq      INTEGER NOT NULL DEFAULT 1 CHECK (next_node_seq > 0),
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE workflow_versions (
    id          UUID PRIMARY KEY,
    workflow_id UUID NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
    version     INTEGER NOT NULL CHECK (version > 0),
    definition  JSONB NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (workflow_id, version),
    UNIQUE (workflow_id, id)
);

ALTER TABLE workflows
    ADD CONSTRAINT workflows_current_version_fk
    FOREIGN KEY (id, current_version_id)
    REFERENCES workflow_versions (workflow_id, id)
    DEFERRABLE INITIALLY DEFERRED;

CREATE TABLE trigger_state (
    workflow_id        UUID PRIMARY KEY REFERENCES workflows(id) ON DELETE CASCADE,
    action_id          TEXT NOT NULL,
    connection_id      UUID REFERENCES connections(id) ON DELETE SET NULL,
    params             JSONB NOT NULL,
    status             TEXT NOT NULL CHECK (status IN ('active', 'paused', 'disabled')),
    cursor             JSONB,
    next_poll_at       TIMESTAMPTZ,
    locked_until       TIMESTAMPTZ,
    consecutive_errors INTEGER NOT NULL DEFAULT 0 CHECK (consecutive_errors >= 0),
    last_error         TEXT,
    webhook            JSONB
);
CREATE INDEX trigger_due ON trigger_state (next_poll_at) WHERE status = 'active';

CREATE TABLE trigger_events (
    id          UUID PRIMARY KEY,
    workflow_id UUID NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
    event_key   TEXT NOT NULL,
    payload     JSONB NOT NULL,
    occurred_at TIMESTAMPTZ NOT NULL,
    detected_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (workflow_id, event_key)
);

CREATE TABLE runs (
    id                  UUID PRIMARY KEY,
    workflow_id         UUID NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
    workflow_version_id UUID NOT NULL REFERENCES workflow_versions(id),
    event_id            UUID NOT NULL UNIQUE REFERENCES trigger_events(id) ON DELETE CASCADE,
    status              TEXT NOT NULL CHECK (status IN ('queued', 'running', 'succeeded', 'failed')),
    error_code          TEXT,
    locked_until        TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at          TIMESTAMPTZ,
    finished_at         TIMESTAMPTZ
);
CREATE INDEX runs_pending ON runs (created_at) WHERE status IN ('queued', 'running');
CREATE INDEX runs_by_workflow ON runs (workflow_id, created_at DESC);

CREATE TABLE run_steps (
    run_id      UUID NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    node_id     TEXT NOT NULL,
    seq         INTEGER NOT NULL,
    status      TEXT NOT NULL CHECK (status IN ('pending', 'running', 'succeeded', 'failed', 'skipped')),
    attempt     INTEGER NOT NULL DEFAULT 0 CHECK (attempt >= 0),
    input       JSONB,
    output      JSONB,
    error       JSONB,
    started_at  TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    PRIMARY KEY (run_id, node_id)
);