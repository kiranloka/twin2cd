use forge_core::ForgeResult;
use serde::Serialize;
use sqlx::AnyPool;

pub struct PushWorkflow<'a> {
    pub project_id: &'a str,
    pub workflow_name: &'a str,
    pub jobs: &'a [PushJob],
    pub repository: &'a str,
    pub source_ref: &'a str,
    pub commit_sha: &'a str,
    pub source_actor: &'a str,
}

pub struct PushJob {
    pub key: String,
    pub name: String,
    pub command: String,
    pub needs: Vec<String>,
    pub execution_spec: String,
}

/// Stores a delivery and queues all matching push workflows in one transaction.
/// GitHub retries are idempotent because the delivery key and runs commit together.
pub async fn record_push_and_queue(
    pool: &AnyPool,
    organization_id: &str,
    delivery_id: &str,
    payload_json: &str,
    workflows: &[PushWorkflow<'_>],
    empty_reason: &str,
) -> ForgeResult<bool> {
    let mut transaction = pool.begin().await.map_err(storage_error)?;
    let inserted = sqlx::query(
        "INSERT INTO webhook_deliveries (organization_id, delivery_id, event, payload_json, received_at, outcome, detail)
         VALUES (?, ?, 'push', ?, ?, ?, ?) ON CONFLICT (organization_id, delivery_id) DO NOTHING",
    )
    .bind(organization_id)
    .bind(delivery_id)
    .bind(payload_json)
    .bind(unix_now())
    .bind(if workflows.is_empty() { "ignored" } else { "queued" })
    .bind(if workflows.is_empty() { empty_reason.to_string() } else { format!("{} workflow run(s) queued", workflows.len()) })
    .execute(&mut *transaction)
    .await
    .map_err(storage_error)?
    .rows_affected() > 0;
    if !inserted {
        transaction.commit().await.map_err(storage_error)?;
        return Ok(false);
    }

    let trigger = format!("github:{delivery_id}");
    for (workflow_index, workflow) in workflows.iter().enumerate() {
        let run_id = format!("run_{}_{}", unique_id(), workflow_index);
        sqlx::query(
            "INSERT INTO workflow_runs (run_id, organization_id, project_id, workflow_name, trigger, status, created_at, repository, source_ref, commit_sha, source_actor)
             VALUES (?, ?, ?, ?, ?, 'queued', ?, ?, ?, ?, ?)",
        )
        .bind(&run_id)
        .bind(organization_id)
        .bind(workflow.project_id)
        .bind(workflow.workflow_name)
        .bind(&trigger)
        .bind(unix_now_i64())
        .bind(workflow.repository)
        .bind(workflow.source_ref)
        .bind(workflow.commit_sha)
        .bind(workflow.source_actor)
        .execute(&mut *transaction)
        .await
        .map_err(storage_error)?;
        let job_ids: std::collections::HashMap<_, _> = workflow
            .jobs
            .iter()
            .enumerate()
            .map(|(index, job)| (job.key.as_str(), format!("{run_id}_{index}")))
            .collect();
        for (index, job) in workflow.jobs.iter().enumerate() {
            let job_id = format!("{run_id}_{index}");
            sqlx::query(
                "INSERT INTO workflow_jobs (job_id, run_id, organization_id, name, command, status, created_at, execution_spec)
                 VALUES (?, ?, ?, ?, ?, 'queued', ?, ?)",
            )
            .bind(&job_id)
            .bind(&run_id)
            .bind(organization_id)
            .bind(&job.name)
            .bind(&job.command)
            .bind(unix_now_i64())
            .bind(&job.execution_spec)
            .execute(&mut *transaction)
            .await
            .map_err(storage_error)?;
            for prerequisite in &job.needs {
                let Some(prerequisite_id) = job_ids.get(prerequisite.as_str()) else {
                    continue;
                };
                sqlx::query("INSERT INTO workflow_job_dependencies (organization_id, run_id, job_id, needs_job_id) VALUES (?, ?, ?, ?)")
                    .bind(organization_id).bind(&run_id).bind(&job_id).bind(prerequisite_id)
                    .execute(&mut *transaction).await.map_err(storage_error)?;
            }
        }
    }
    transaction.commit().await.map_err(storage_error)?;
    Ok(true)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct WebhookDeliveryRow {
    pub delivery_id: String,
    pub event: String,
    pub received_at: String,
    pub outcome: String,
    pub detail: String,
}

pub async fn record_delivery(
    pool: &AnyPool,
    organization_id: &str,
    delivery_id: &str,
    event: &str,
    payload_json: &str,
    detail: &str,
) -> ForgeResult<bool> {
    let result = sqlx::query(
        "INSERT INTO webhook_deliveries (organization_id, delivery_id, event, payload_json, received_at, outcome, detail)
         VALUES (?, ?, ?, ?, ?, 'ignored', ?)
         ON CONFLICT (organization_id, delivery_id) DO NOTHING",
    )
    .bind(organization_id)
    .bind(delivery_id)
    .bind(event)
    .bind(payload_json)
    .bind(unix_now())
    .bind(detail)
    .execute(pool)
    .await
    .map_err(|error| forge_core::ForgeError::Storage(error.to_string()))?;
    Ok(result.rows_affected() > 0)
}

pub async fn list_for_org(
    pool: &AnyPool,
    organization_id: &str,
    limit: i64,
) -> ForgeResult<Vec<WebhookDeliveryRow>> {
    let rows = sqlx::query_as::<_, WebhookDeliveryRow>(
        "SELECT delivery_id, event, received_at, outcome, detail FROM webhook_deliveries
         WHERE organization_id = ? ORDER BY received_at DESC LIMIT ?",
    )
    .bind(organization_id)
    .bind(limit.clamp(1, 200))
    .fetch_all(pool)
    .await
    .map_err(|error| forge_core::ForgeError::Storage(error.to_string()))?;
    Ok(rows)
}

fn unix_now() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "0".into())
}

fn unix_now_i64() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn unique_id() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
}

fn storage_error(error: sqlx::Error) -> forge_core::ForgeError {
    forge_core::ForgeError::Storage(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn records_ignored_delivery_and_preserves_first_outcome_on_duplicate() {
        sqlx::any::install_default_drivers();
        let pool = sqlx::any::AnyPoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO organizations (id, slug, name, created_at) VALUES ('org', 'org', 'Org', '0')").execute(&pool).await.unwrap();
        assert!(
            record_delivery(&pool, "org", "delivery", "push", "{}", "Invalid revision")
                .await
                .unwrap()
        );
        assert!(
            !record_delivery(&pool, "org", "delivery", "push", "{}", "Other reason")
                .await
                .unwrap()
        );
        let records = list_for_org(&pool, "org", 20).await.unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].outcome, "ignored");
        assert_eq!(records[0].detail, "Invalid revision");
    }
}
