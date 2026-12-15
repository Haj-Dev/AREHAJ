use crate::workflow::{CompiledTrigger, ConnectionSummary, ServiceId};
use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{postgres::PgPool, postgres::PgRow, Postgres, Row, Transaction};
use uuid::Uuid;

#[derive(Clone)]
pub struct WorkflowStore {
    db: PgPool,
}

#[derive(Clone, Debug)]
pub struct StoredWorkflow {
    pub id: Uuid,
    pub user_id: i32,
    pub name: String,
    pub enabled: bool,
    pub version_id: Uuid,
    pub version: i32,
    pub definition: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// One row of the workflow list: everything but the definition.
#[derive(Clone, Debug)]
pub struct WorkflowSummary {
    pub id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub version: i32,
    pub trigger_action: Option<String>,
    pub latest_run_status: Option<String>,
    pub latest_run_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct StoredRun {
    pub id: Uuid,
    pub status: String,
    pub error_code: Option<String>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug)]
pub struct StoredConnection {
    pub id: Uuid,
    pub service_id: String,
    pub external_account: String,
    pub scopes: Vec<String>,
    pub status: String,
    pub expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// The trigger of a compiled version, as `trigger_state` stores it.
#[derive(Clone, Debug)]
pub struct TriggerSpec {
    pub action_id: String,
    pub connection_id: Option<Uuid>,
    pub params: Value,
}

impl TriggerSpec {
    pub fn from_compiled(trigger: &CompiledTrigger) -> Result<Self> {
        Ok(Self {
            action_id: trigger.action.0.clone(),
            connection_id: trigger.connection_id,
            params: serde_json::to_value(&trigger.params)?,
        })
    }
}

#[derive(Debug)]
pub enum SetEnabledOutcome {
    NotFound,
    /// The current version is not the one the caller validated.
    VersionChanged,
    Done(StoredWorkflow),
}

/// The workflow-with-current-version query, filtered by id and owner.
macro_rules! select_workflow {
    () => {
        "SELECT w.id, w.user_id, w.name, w.enabled, w.created_at, w.updated_at, \
                v.id AS version_id, v.version, v.definition \
           FROM workflows w \
           JOIN workflow_versions v ON v.id = w.current_version_id \
          WHERE w.id = $1 AND w.user_id = $2"
    };
}

/// True in the trigger upsert when the stored trigger differs from the new one.
macro_rules! trigger_changed {
    () => {
        "(trigger_state.action_id IS DISTINCT FROM EXCLUDED.action_id \
          OR trigger_state.connection_id IS DISTINCT FROM EXCLUDED.connection_id \
          OR trigger_state.params IS DISTINCT FROM EXCLUDED.params)"
    };
}

impl WorkflowStore {
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }

    /// Creates a disabled workflow with version 1 and its trigger state.
    pub async fn create(
        &self,
        user_id: i32,
        name: &str,
        definition: Value,
        trigger: &TriggerSpec,
    ) -> Result<StoredWorkflow> {
        let name = name.trim();
        if name.is_empty() {
            return Err(anyhow!("workflow name must not be empty"));
        }
        let mut transaction = self.db.begin().await?;
        let workflow_id = Uuid::new_v4();
        let version_id = Uuid::new_v4();

        sqlx::query("INSERT INTO workflows (id, user_id, name) VALUES ($1, $2, $3)")
            .bind(workflow_id)
            .bind(user_id)
            .bind(name)
            .execute(&mut *transaction)
            .await?;

        sqlx::query(
            "INSERT INTO workflow_versions (id, workflow_id, version, definition) \
             VALUES ($1, $2, 1, $3)",
        )
        .bind(version_id)
        .bind(workflow_id)
        .bind(&definition)
        .execute(&mut *transaction)
        .await?;

        sqlx::query(
            "UPDATE workflows SET current_version_id = $2, updated_at = now() WHERE id = $1",
        )
        .bind(workflow_id)
        .bind(version_id)
        .execute(&mut *transaction)
        .await?;

        sqlx::query(
            "INSERT INTO trigger_state (workflow_id, action_id, connection_id, params, status) \
             VALUES ($1, $2, $3, $4, 'disabled')",
        )
        .bind(workflow_id)
        .bind(&trigger.action_id)
        .bind(trigger.connection_id)
        .bind(&trigger.params)
        .execute(&mut *transaction)
        .await?;

        let workflow = fetch_workflow(&mut transaction, workflow_id, user_id)
            .await?
            .ok_or_else(|| anyhow!("created workflow disappeared"))?;
        transaction.commit().await?;
        Ok(workflow)
    }

    /// Saves a new version (and the name). When the trigger changed, its
    /// cursor is dropped so an enabled workflow starts again from "now".
    /// Returns `None` when the user owns no such workflow.
    pub async fn save_version(
        &self,
        workflow_id: Uuid,
        user_id: i32,
        name: &str,
        definition: Value,
        trigger: &TriggerSpec,
    ) -> Result<Option<StoredWorkflow>> {
        let name = name.trim();
        if name.is_empty() {
            return Err(anyhow!("workflow name must not be empty"));
        }
        let mut transaction = self.db.begin().await?;
        let locked =
            sqlx::query("SELECT 1 FROM workflows WHERE id = $1 AND user_id = $2 FOR UPDATE")
                .bind(workflow_id)
                .bind(user_id)
                .fetch_optional(&mut *transaction)
                .await?;
        if locked.is_none() {
            return Ok(None);
        }
        let version: i32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version), 0) + 1 FROM workflow_versions WHERE workflow_id = $1",
        )
        .bind(workflow_id)
        .fetch_one(&mut *transaction)
        .await?;
        let version_id = Uuid::new_v4();

        sqlx::query(
            "INSERT INTO workflow_versions (id, workflow_id, version, definition) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(version_id)
        .bind(workflow_id)
        .bind(version)
        .bind(&definition)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "UPDATE workflows SET current_version_id = $2, name = $3, updated_at = now() \
              WHERE id = $1",
        )
        .bind(workflow_id)
        .bind(version_id)
        .bind(name)
        .execute(&mut *transaction)
        .await?;
        upsert_trigger(&mut transaction, workflow_id, trigger, None).await?;

        let workflow = fetch_workflow(&mut transaction, workflow_id, user_id).await?;
        transaction.commit().await?;
        Ok(workflow)
    }

    pub async fn get(&self, workflow_id: Uuid, user_id: i32) -> Result<Option<StoredWorkflow>> {
        let row = sqlx::query(select_workflow!())
            .bind(workflow_id)
            .bind(user_id)
            .fetch_optional(&self.db)
            .await?;
        row.map(|row| workflow_from_row(&row)).transpose()
    }

    pub async fn list(&self, user_id: i32) -> Result<Vec<WorkflowSummary>> {
        let rows = sqlx::query(
            r#"
                SELECT w.id, w.name, w.enabled, w.created_at, w.updated_at, v.version,
                       t.action_id, latest.status AS latest_run_status,
                       latest.created_at AS latest_run_at
                  FROM workflows w
                  JOIN workflow_versions v ON v.id = w.current_version_id
                  LEFT JOIN trigger_state t ON t.workflow_id = w.id
                  LEFT JOIN LATERAL (
                       SELECT CASE
                                  WHEN r.status = 'succeeded' AND NOT EXISTS (
                                      SELECT 1 FROM run_steps rs
                                       WHERE rs.run_id = r.id AND rs.status = 'succeeded'
                                  ) THEN 'no_action'
                                  ELSE r.status
                              END AS status, r.created_at
                         FROM runs r
                        WHERE r.workflow_id = w.id
                        ORDER BY r.created_at DESC
                        LIMIT 1
                  ) latest ON true
                 WHERE w.user_id = $1
                 ORDER BY w.updated_at DESC, w.id
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.db)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(WorkflowSummary {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                    enabled: row.try_get("enabled")?,
                    version: row.try_get("version")?,
                    trigger_action: row.try_get("action_id")?,
                    latest_run_status: row.try_get("latest_run_status")?,
                    latest_run_at: row.try_get("latest_run_at")?,
                    created_at: row.try_get("created_at")?,
                    updated_at: row.try_get("updated_at")?,
                })
            })
            .collect()
    }

    pub async fn runs(&self, workflow_id: Uuid, user_id: i32) -> Result<Vec<StoredRun>> {
        let rows = sqlx::query(
            r#"
                SELECT r.id,
                       CASE
                           WHEN r.status = 'succeeded' AND NOT EXISTS (
                               SELECT 1 FROM run_steps rs
                                WHERE rs.run_id = r.id AND rs.status = 'succeeded'
                           ) THEN 'no_action'
                           ELSE r.status
                       END AS status,
                       r.error_code, r.created_at, r.started_at, r.finished_at
                  FROM runs r
                  JOIN workflows w ON w.id = r.workflow_id
                 WHERE r.workflow_id = $1 AND w.user_id = $2
                 ORDER BY r.created_at DESC
                 LIMIT 100
            "#,
        )
        .bind(workflow_id)
        .bind(user_id)
        .fetch_all(&self.db)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(StoredRun {
                    id: row.try_get("id")?,
                    status: row.try_get("status")?,
                    error_code: row.try_get("error_code")?,
                    created_at: row.try_get("created_at")?,
                    started_at: row.try_get("started_at")?,
                    finished_at: row.try_get("finished_at")?,
                })
            })
            .collect()
    }

    /// Enables the workflow, arming its trigger with an empty cursor: the
    /// scheduler calls `init_cursor` on its first tick, so events before
    /// that are ignored. `trigger` and `version_id` come from compiling the
    /// current version; nothing changes if another version was saved since.
    /// Enabling an enabled workflow whose trigger is not active (paused after
    /// an authorization failure) arms it again.
    pub async fn enable(
        &self,
        workflow_id: Uuid,
        user_id: i32,
        version_id: Uuid,
        trigger: &TriggerSpec,
    ) -> Result<SetEnabledOutcome> {
        let mut transaction = self.db.begin().await?;
        let row = sqlx::query(
            "SELECT w.current_version_id, w.enabled, t.status \
               FROM workflows w LEFT JOIN trigger_state t ON t.workflow_id = w.id \
              WHERE w.id = $1 AND w.user_id = $2 FOR UPDATE OF w",
        )
        .bind(workflow_id)
        .bind(user_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(row) = row else {
            return Ok(SetEnabledOutcome::NotFound);
        };
        let current: Option<Uuid> = row.try_get("current_version_id")?;
        if current != Some(version_id) {
            return Ok(SetEnabledOutcome::VersionChanged);
        }
        let enabled: bool = row.try_get("enabled")?;
        let status: Option<String> = row.try_get("status")?;
        if !(enabled && status.as_deref() == Some("active")) {
            upsert_trigger(&mut transaction, workflow_id, trigger, Some("active")).await?;
            sqlx::query("UPDATE workflows SET enabled = true, updated_at = now() WHERE id = $1")
                .bind(workflow_id)
                .execute(&mut *transaction)
                .await?;
        }
        let workflow = fetch_workflow(&mut transaction, workflow_id, user_id)
            .await?
            .ok_or_else(|| anyhow!("workflow disappeared"))?;
        transaction.commit().await?;
        Ok(SetEnabledOutcome::Done(workflow))
    }

    /// Disables the workflow and stops its trigger. Returns `None` when the
    /// user owns no such workflow.
    pub async fn disable(&self, workflow_id: Uuid, user_id: i32) -> Result<Option<StoredWorkflow>> {
        let mut transaction = self.db.begin().await?;
        let updated = sqlx::query(
            "UPDATE workflows SET enabled = false, \
                    updated_at = CASE WHEN enabled THEN now() ELSE updated_at END \
              WHERE id = $1 AND user_id = $2",
        )
        .bind(workflow_id)
        .bind(user_id)
        .execute(&mut *transaction)
        .await?;
        if updated.rows_affected() == 0 {
            return Ok(None);
        }
        sqlx::query(
            "UPDATE trigger_state SET status = 'disabled', cursor = NULL, next_poll_at = NULL, \
                    locked_until = NULL \
              WHERE workflow_id = $1",
        )
        .bind(workflow_id)
        .execute(&mut *transaction)
        .await?;
        let workflow = fetch_workflow(&mut transaction, workflow_id, user_id).await?;
        transaction.commit().await?;
        Ok(workflow)
    }

    /// Deletes the workflow with its versions, trigger state and runs.
    pub async fn delete(&self, workflow_id: Uuid, user_id: i32) -> Result<bool> {
        let deleted = sqlx::query("DELETE FROM workflows WHERE id = $1 AND user_id = $2")
            .bind(workflow_id)
            .bind(user_id)
            .execute(&self.db)
            .await?;
        Ok(deleted.rows_affected() > 0)
    }

    pub async fn user_exists(&self, user_id: i32) -> Result<bool> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
                .bind(user_id)
                .fetch_one(&self.db)
                .await?,
        )
    }

    /// The user's connections, without their tokens.
    pub async fn connections(&self, user_id: i32) -> Result<Vec<StoredConnection>> {
        let rows = sqlx::query(
            "SELECT id, service_id, external_account, scopes, status, expires_at, created_at \
               FROM connections WHERE user_id = $1 \
              ORDER BY service_id, external_account",
        )
        .bind(user_id)
        .fetch_all(&self.db)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(StoredConnection {
                    id: row.try_get("id")?,
                    service_id: row.try_get("service_id")?,
                    external_account: row.try_get("external_account")?,
                    scopes: row.try_get("scopes")?,
                    status: row.try_get("status")?,
                    expires_at: row.try_get("expires_at")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect()
    }

    pub async fn connection_summaries(&self, user_id: i32) -> Result<Vec<ConnectionSummary>> {
        let rows = sqlx::query(
            "SELECT id, user_id, service_id, scopes, status FROM connections WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_all(&self.db)
        .await?;

        rows.into_iter()
            .map(|row| {
                let status: String = row.try_get("status")?;
                Ok(ConnectionSummary {
                    id: row.try_get("id")?,
                    user_id: row.try_get("user_id")?,
                    service: ServiceId(row.try_get("service_id")?),
                    scopes: row.try_get("scopes")?,
                    active: status == "active",
                })
            })
            .collect()
    }

    pub async fn allocate_node_ids(
        &self,
        workflow_id: Uuid,
        user_id: i32,
        count: i32,
    ) -> Result<Vec<String>> {
        if count <= 0 {
            return Err(anyhow!("node id allocation count must be positive"));
        }
        let first: Option<i32> = sqlx::query_scalar(
            "UPDATE workflows \
                SET next_node_seq = next_node_seq + $3, updated_at = now() \
              WHERE id = $1 AND user_id = $2 \
          RETURNING next_node_seq - $3",
        )
        .bind(workflow_id)
        .bind(user_id)
        .bind(count)
        .fetch_optional(&self.db)
        .await?;
        let first = first.ok_or_else(|| anyhow!("workflow not found"))?;

        Ok((first..first + count)
            .map(|sequence| format!("node_{sequence}"))
            .collect())
    }
}

async fn fetch_workflow(
    transaction: &mut Transaction<'_, Postgres>,
    workflow_id: Uuid,
    user_id: i32,
) -> Result<Option<StoredWorkflow>> {
    let row = sqlx::query(select_workflow!())
        .bind(workflow_id)
        .bind(user_id)
        .fetch_optional(&mut **transaction)
        .await?;
    row.map(|row| workflow_from_row(&row)).transpose()
}

/// Writes the trigger into `trigger_state`. With `arm` set, the status
/// becomes that value and the trigger restarts with an empty cursor, due
/// now. Without it, the status is kept and the cursor is only dropped when
/// the trigger changed (an active trigger is then due again now).
async fn upsert_trigger(
    transaction: &mut Transaction<'_, Postgres>,
    workflow_id: Uuid,
    trigger: &TriggerSpec,
    arm: Option<&str>,
) -> Result<()> {
    sqlx::query(concat!(
        "INSERT INTO trigger_state (workflow_id, action_id, connection_id, params, status, \
                                    next_poll_at) \
         VALUES ($1, $2, $3, $4, COALESCE($5, 'disabled'), \
                 CASE WHEN $5 IS NULL THEN NULL ELSE now() END) \
         ON CONFLICT (workflow_id) DO UPDATE SET \
             action_id = EXCLUDED.action_id, \
             connection_id = EXCLUDED.connection_id, \
             params = EXCLUDED.params, \
             status = COALESCE($5, trigger_state.status), \
             locked_until = CASE WHEN $5 IS NOT NULL THEN NULL \
                                 ELSE trigger_state.locked_until END, \
             cursor = CASE WHEN $5 IS NOT NULL OR ",
        trigger_changed!(),
        " THEN NULL ELSE trigger_state.cursor END, \
             next_poll_at = CASE \
                 WHEN $5 IS NOT NULL THEN now() \
                 WHEN trigger_state.status = 'active' AND ",
        trigger_changed!(),
        " THEN now() ELSE trigger_state.next_poll_at END, \
             consecutive_errors = CASE WHEN $5 IS NOT NULL OR ",
        trigger_changed!(),
        " THEN 0 ELSE trigger_state.consecutive_errors END, \
             last_error = CASE WHEN $5 IS NOT NULL OR ",
        trigger_changed!(),
        " THEN NULL ELSE trigger_state.last_error END"
    ))
    .bind(workflow_id)
    .bind(&trigger.action_id)
    .bind(trigger.connection_id)
    .bind(&trigger.params)
    .bind(arm)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

fn workflow_from_row(row: &PgRow) -> Result<StoredWorkflow> {
    Ok(StoredWorkflow {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        name: row.try_get("name")?,
        enabled: row.try_get("enabled")?,
        version_id: row.try_get("version_id")?,
        version: row.try_get("version")?,
        definition: row.try_get("definition")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}
