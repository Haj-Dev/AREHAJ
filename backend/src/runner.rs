use crate::oauth::{CredentialVault, GoogleOAuthConfig, TokenCipher};
use crate::store::WorkflowStore;
use crate::workflow::{
    compile, ActionImpl, CompiledSequence, ConnectorError, ExecCtx, Executor, ExecutorConfig,
    HookKind, Outputs, Registry, StepStatus, ValidationLimits, WorkflowDefinition,
};
use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde_json::Value as JsonValue;
use sqlx::{postgres::PgPool, Row};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

const IDLE_INTERVAL: Duration = Duration::from_secs(1);
const CLAIM_LEASE: ChronoDuration = ChronoDuration::minutes(10);

pub fn start(
    db: PgPool,
    registry: Arc<Registry>,
    oauth: GoogleOAuthConfig,
    cipher: TokenCipher,
) -> Result<()> {
    let executor = Executor::new(registry.clone(), ExecutorConfig::default())?;
    let vault = CredentialVault::new(db.clone(), oauth, cipher);
    let runner = WorkflowRunner {
        db,
        registry,
        executor,
        vault,
        http: reqwest::Client::new(),
    };
    tokio::spawn(runner.run());
    Ok(())
}

struct WorkflowRunner {
    db: PgPool,
    registry: Arc<Registry>,
    executor: Executor,
    vault: CredentialVault,
    http: reqwest::Client,
}

struct TriggerJob {
    workflow_id: Uuid,
    user_id: i32,
    version_id: Uuid,
    action_id: String,
    connection_id: Option<Uuid>,
    params: JsonValue,
    cursor: Option<JsonValue>,
    definition: JsonValue,
    lease_until: DateTime<Utc>,
}

struct RunJob {
    id: Uuid,
    user_id: i32,
    definition: JsonValue,
    payload: JsonValue,
}

impl WorkflowRunner {
    async fn run(self) {
        loop {
            let mut did_work = false;
            match self.claim_trigger().await {
                Ok(Some(job)) => {
                    did_work = true;
                    if let Err((message, pause)) = self.process_trigger(&job).await {
                        if let Err(error) = self.fail_trigger(&job, &message, pause).await {
                            eprintln!("could not record trigger failure: {error:#}");
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => eprintln!("could not claim workflow trigger: {error:#}"),
            }

            match self.claim_run().await {
                Ok(Some(job)) => {
                    did_work = true;
                    if let Err(error) = self.process_run(job).await {
                        eprintln!("could not process workflow run: {error:#}");
                    }
                }
                Ok(None) => {}
                Err(error) => eprintln!("could not claim workflow run: {error:#}"),
            }

            if !did_work {
                tokio::time::sleep(IDLE_INTERVAL).await;
            }
        }
    }

    async fn claim_trigger(&self) -> Result<Option<TriggerJob>> {
        let lease_until = Utc::now() + CLAIM_LEASE;
        let row = sqlx::query(
            "WITH candidate AS (\
                 SELECT t.workflow_id FROM trigger_state t \
                 JOIN workflows w ON w.id = t.workflow_id \
                 WHERE t.status = 'active' AND w.enabled \
                   AND t.next_poll_at <= now() \
                   AND (t.locked_until IS NULL OR t.locked_until <= now()) \
                 ORDER BY t.next_poll_at, t.workflow_id \
                 FOR UPDATE OF t SKIP LOCKED LIMIT 1\
             ) \
             UPDATE trigger_state t SET locked_until = $1 \
             FROM candidate c, workflows w, workflow_versions v \
             WHERE t.workflow_id = c.workflow_id AND w.id = t.workflow_id \
               AND v.id = w.current_version_id \
             RETURNING t.workflow_id, w.user_id, v.id AS version_id, v.definition, \
                       t.action_id, t.connection_id, t.params, t.cursor",
        )
        .bind(lease_until)
        .fetch_optional(&self.db)
        .await?;

        row.map(|row| {
            Ok(TriggerJob {
                workflow_id: row.try_get("workflow_id")?,
                user_id: row.try_get("user_id")?,
                version_id: row.try_get("version_id")?,
                definition: row.try_get("definition")?,
                action_id: row.try_get("action_id")?,
                connection_id: row.try_get("connection_id")?,
                params: row.try_get("params")?,
                cursor: row.try_get("cursor")?,
                lease_until,
            })
        })
        .transpose()
    }

    async fn process_trigger(&self, job: &TriggerJob) -> std::result::Result<(), (String, bool)> {
        let definition = parse_definition(&job.definition).map_err(|error| (error, true))?;
        let connections = WorkflowStore::new(self.db.clone())
            .connection_summaries(job.user_id)
            .await
            .map_err(|error| (error.to_string(), false))?;
        let workflow = compile(
            &definition,
            job.user_id,
            self.registry.as_ref(),
            &connections,
            ValidationLimits::default(),
        )
        .map_err(|errors| {
            (
                format!("saved workflow no longer validates: {errors:?}"),
                true,
            )
        })?;

        let action_id = crate::workflow::ActionId(job.action_id.clone());
        let action = match self.registry.action_impl(&action_id) {
            Some(ActionImpl::Poll(action)) => action,
            Some(ActionImpl::Webhook(_)) => {
                return Err((
                    "webhook triggers are not supported by the runner".to_owned(),
                    true,
                ));
            }
            None => return Err(("trigger action is not registered".to_owned(), true)),
        };
        if workflow.trigger.action != action_id {
            return Err((
                "trigger state does not match the saved workflow".to_owned(),
                true,
            ));
        }
        let interval = match action.descriptor().hook {
            HookKind::Poll { default_interval_s } => {
                ChronoDuration::seconds(default_interval_s.clamp(1, 86_400) as i64)
            }
            HookKind::Webhook => return Err(("trigger action is not pollable".to_owned(), true)),
        };
        let params = serde_json::from_value(job.params.clone()).map_err(|error| {
            (
                format!("stored trigger parameters are invalid: {error}"),
                true,
            )
        })?;
        let credential_ids = job.connection_id.into_iter().collect::<Vec<_>>();
        let credentials = self
            .vault
            .load_for_user(job.user_id, &credential_ids)
            .await
            .map_err(|error| {
                let message = error.to_string();
                let pause = message.contains("requires reauthorization");
                (message, pause)
            })?;
        let context = ExecCtx {
            credentials: job
                .connection_id
                .and_then(|connection_id| credentials.get(&connection_id)),
            trigger_payload: None,
            http: &self.http,
            idempotency_key: None,
        };

        let poll_result = if let Some(cursor) = &job.cursor {
            action.poll(&context, &params, cursor).await
        } else {
            let cursor = action
                .init_cursor(&context, &params)
                .await
                .map_err(|error| {
                    let pause = matches!(
                        error,
                        ConnectorError::AuthRevoked | ConnectorError::Permanent { .. }
                    );
                    (error.to_string(), pause)
                })?;
            return self
                .save_poll(job, cursor, Vec::new(), interval)
                .await
                .map_err(|error| (error.to_string(), false));
        };
        match poll_result {
            Ok(result) => self
                .save_poll(job, result.next, result.events, interval)
                .await
                .map_err(|error| (error.to_string(), false)),
            Err(error) => Err((
                error.to_string(),
                matches!(
                    error,
                    ConnectorError::AuthRevoked | ConnectorError::Permanent { .. }
                ),
            )),
        }
    }

    async fn save_poll(
        &self,
        job: &TriggerJob,
        cursor: JsonValue,
        events: Vec<crate::workflow::Event>,
        interval: ChronoDuration,
    ) -> Result<()> {
        let mut transaction = self.db.begin().await?;
        let updated = sqlx::query(
            "UPDATE trigger_state t SET cursor = $3, next_poll_at = now() + $4, \
                    locked_until = NULL, consecutive_errors = 0, last_error = NULL \
             WHERE t.workflow_id = $1 AND t.locked_until = $2 AND t.status = 'active' \
               AND EXISTS (SELECT 1 FROM workflows w WHERE w.id = t.workflow_id \
                           AND w.enabled AND w.current_version_id = $5)",
        )
        .bind(job.workflow_id)
        .bind(job.lease_until)
        .bind(cursor)
        .bind(interval)
        .bind(job.version_id)
        .execute(&mut *transaction)
        .await?;
        if updated.rows_affected() == 0 {
            transaction.rollback().await?;
            return Ok(());
        }

        for event in events {
            let event_id = Uuid::new_v4();
            let payload = serde_json::to_value(event.payload)?;
            let inserted = sqlx::query(
                "INSERT INTO trigger_events (id, workflow_id, event_key, payload, occurred_at) \
                 VALUES ($1, $2, $3, $4, $5) ON CONFLICT (workflow_id, event_key) DO NOTHING \
                 RETURNING id",
            )
            .bind(event_id)
            .bind(job.workflow_id)
            .bind(event.key)
            .bind(payload)
            .bind(event.occurred_at)
            .fetch_optional(&mut *transaction)
            .await?;
            if inserted.is_some() {
                sqlx::query(
                    "INSERT INTO runs (id, workflow_id, workflow_version_id, event_id, status) \
                     VALUES ($1, $2, $3, $4, 'queued')",
                )
                .bind(Uuid::new_v4())
                .bind(job.workflow_id)
                .bind(job.version_id)
                .bind(event_id)
                .execute(&mut *transaction)
                .await?;
            }
        }
        transaction.commit().await?;
        Ok(())
    }

    async fn fail_trigger(&self, job: &TriggerJob, message: &str, pause: bool) -> Result<()> {
        let mut transaction = self.db.begin().await?;
        if pause {
            sqlx::query(
                "UPDATE trigger_state SET status = 'paused', locked_until = NULL, \
                        consecutive_errors = consecutive_errors + 1, last_error = $3 \
                 WHERE workflow_id = $1 AND locked_until = $2",
            )
            .bind(job.workflow_id)
            .bind(job.lease_until)
            .bind(message)
            .execute(&mut *transaction)
            .await?;
        } else {
            sqlx::query(
                "UPDATE trigger_state SET locked_until = NULL, \
                        next_poll_at = now() + make_interval(secs => \
                            LEAST(300, power(2, LEAST(consecutive_errors, 8))::integer)), \
                        consecutive_errors = consecutive_errors + 1, last_error = $3 \
                 WHERE workflow_id = $1 AND locked_until = $2",
            )
            .bind(job.workflow_id)
            .bind(job.lease_until)
            .bind(message)
            .execute(&mut *transaction)
            .await?;
        }
        if pause && message.contains("authorization") {
            if let Some(connection_id) = job.connection_id {
                sqlx::query("UPDATE connections SET status = 'needs_reauth' WHERE id = $1")
                    .bind(connection_id)
                    .execute(&mut *transaction)
                    .await?;
            }
        }
        transaction.commit().await?;
        Ok(())
    }

    async fn claim_run(&self) -> Result<Option<RunJob>> {
        let lease_until = Utc::now() + CLAIM_LEASE;
        let row = sqlx::query(
            "WITH candidate AS (\
                 SELECT id FROM runs WHERE status = 'queued' OR \
                     (status = 'running' AND (locked_until IS NULL OR locked_until <= now())) \
                 ORDER BY created_at, id FOR UPDATE SKIP LOCKED LIMIT 1\
             ) \
             UPDATE runs r SET status = 'running', locked_until = $1, \
                    started_at = COALESCE(started_at, now()) \
             FROM candidate c, workflows w, workflow_versions v, trigger_events e \
             WHERE r.id = c.id AND w.id = r.workflow_id AND v.id = r.workflow_version_id \
               AND e.id = r.event_id \
             RETURNING r.id, r.workflow_id, w.user_id, v.definition, e.payload",
        )
        .bind(lease_until)
        .fetch_optional(&self.db)
        .await?;
        row.map(|row| {
            Ok(RunJob {
                id: row.try_get("id")?,
                user_id: row.try_get("user_id")?,
                definition: row.try_get("definition")?,
                payload: row.try_get("payload")?,
            })
        })
        .transpose()
    }

    async fn process_run(&self, job: RunJob) -> Result<()> {
        let result = self.execute_run(&job).await;
        match result {
            Ok(outcome) => {
                let mut transaction = self.db.begin().await?;
                sqlx::query("DELETE FROM run_steps WHERE run_id = $1")
                    .bind(job.id)
                    .execute(&mut *transaction)
                    .await?;
                for step in &outcome.steps {
                    let (status, error) = match step.status {
                        StepStatus::Succeeded => ("succeeded", None),
                        StepStatus::Failed => ("failed", step.error.as_ref()),
                        StepStatus::Skipped => ("skipped", step.error.as_ref()),
                    };
                    sqlx::query(
                        "INSERT INTO run_steps \
                            (run_id, node_id, seq, status, attempt, input, output, error, finished_at) \
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now())",
                    )
                    .bind(job.id)
                    .bind(&step.node_id.0)
                    .bind(i32::try_from(step.sequence).unwrap_or(i32::MAX))
                    .bind(status)
                    .bind(i32::try_from(step.attempt).unwrap_or(i32::MAX))
                    .bind(step.input.as_ref().map(serde_json::to_value).transpose()?)
                    .bind(step.output.as_ref().map(serde_json::to_value).transpose()?)
                    .bind(error.map(|message| serde_json::json!({"message": message})))
                    .execute(&mut *transaction)
                    .await?;
                }
                let status = if outcome.succeeded {
                    "succeeded"
                } else {
                    "failed"
                };
                sqlx::query(
                    "UPDATE runs SET status = $2, error_code = $3, locked_until = NULL, finished_at = now() \
                     WHERE id = $1",
                )
                .bind(job.id)
                .bind(status)
                .bind((!outcome.succeeded).then_some("step_failed"))
                .execute(&mut *transaction)
                .await?;
                transaction.commit().await?;
            }
            Err(error) => {
                sqlx::query(
                    "UPDATE runs SET status = 'failed', error_code = 'runtime_error', \
                            locked_until = NULL, finished_at = now() WHERE id = $1",
                )
                .bind(job.id)
                .execute(&self.db)
                .await?;
                eprintln!("workflow run {} failed: {error:#}", job.id);
            }
        }
        Ok(())
    }

    async fn execute_run(&self, job: &RunJob) -> Result<crate::workflow::ExecutionOutcome> {
        let definition = parse_definition(&job.definition).map_err(anyhow::Error::msg)?;
        let store = WorkflowStore::new(self.db.clone());
        let connections = store.connection_summaries(job.user_id).await?;
        let workflow = compile(
            &definition,
            job.user_id,
            self.registry.as_ref(),
            &connections,
            ValidationLimits::default(),
        )
        .map_err(|errors| anyhow!("saved workflow no longer validates: {errors:?}"))?;
        let mut connection_ids = HashSet::new();
        if let Some(id) = workflow.trigger.connection_id {
            connection_ids.insert(id);
        }
        collect_connection_ids(&workflow.body, &mut connection_ids);
        let ids = connection_ids.into_iter().collect::<Vec<_>>();
        let credentials = self.vault.load_for_user(job.user_id, &ids).await?;
        let payload: Outputs = serde_json::from_value(job.payload.clone())
            .context("stored trigger event payload is invalid")?;
        Ok(self
            .executor
            .execute(&workflow, payload, job.id, &credentials)
            .await)
    }
}

fn parse_definition(value: &JsonValue) -> std::result::Result<WorkflowDefinition, String> {
    serde_json::from_value(value.clone()).map_err(|error| error.to_string())
}

fn collect_connection_ids(sequence: &CompiledSequence, ids: &mut HashSet<Uuid>) {
    for reaction in &sequence.steps {
        if let Some(id) = reaction.connection_id {
            ids.insert(id);
        }
    }
    if let Some(condition) = &sequence.branch {
        collect_connection_ids(&condition.then, ids);
        collect_connection_ids(&condition.otherwise, ids);
    }
}
