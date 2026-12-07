use crate::workflow::{ConnectionSummary, ServiceId};
use anyhow::{anyhow, Result};
use serde_json::Value;
use sqlx::{postgres::PgPool, Row};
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
}

impl WorkflowStore {
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }

    pub async fn create(
        &self,
        user_id: i32,
        name: &str,
        definition: Value,
    ) -> Result<StoredWorkflow> {
        let mut transaction = self.db.begin().await?;
        let workflow_id = Uuid::new_v4();
        let version_id = Uuid::new_v4();
        let name = name.trim();
        if name.is_empty() {
            return Err(anyhow!("workflow name must not be empty"));
        }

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
        transaction.commit().await?;

        Ok(StoredWorkflow {
            id: workflow_id,
            user_id,
            name: name.to_owned(),
            enabled: false,
            version_id,
            version: 1,
            definition,
        })
    }

    pub async fn save_version(
        &self,
        workflow_id: Uuid,
        user_id: i32,
        definition: Value,
    ) -> Result<StoredWorkflow> {
        let mut transaction = self.db.begin().await?;
        let workflow = sqlx::query(
            "SELECT name, enabled FROM workflows \
             WHERE id = $1 AND user_id = $2 FOR UPDATE",
        )
        .bind(workflow_id)
        .bind(user_id)
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or_else(|| anyhow!("workflow not found"))?;
        let name: String = workflow.try_get("name")?;
        let enabled: bool = workflow.try_get("enabled")?;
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
            "UPDATE workflows SET current_version_id = $2, updated_at = now() WHERE id = $1",
        )
        .bind(workflow_id)
        .bind(version_id)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;

        Ok(StoredWorkflow {
            id: workflow_id,
            user_id,
            name,
            enabled,
            version_id,
            version,
            definition,
        })
    }

    pub async fn get(&self, workflow_id: Uuid, user_id: i32) -> Result<StoredWorkflow> {
        let row = sqlx::query(
            "SELECT w.id, w.user_id, w.name, w.enabled, v.id AS version_id, \
                    v.version, v.definition \
               FROM workflows w \
               JOIN workflow_versions v ON v.id = w.current_version_id \
              WHERE w.id = $1 AND w.user_id = $2",
        )
        .bind(workflow_id)
        .bind(user_id)
        .fetch_optional(&self.db)
        .await?
        .ok_or_else(|| anyhow!("workflow not found"))?;

        Ok(StoredWorkflow {
            id: row.try_get("id")?,
            user_id: row.try_get("user_id")?,
            name: row.try_get("name")?,
            enabled: row.try_get("enabled")?,
            version_id: row.try_get("version_id")?,
            version: row.try_get("version")?,
            definition: row.try_get("definition")?,
        })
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
