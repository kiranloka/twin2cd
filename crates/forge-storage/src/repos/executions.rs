use forge_core::ForgeResult;
use serde::Serialize;
use sqlx::AnyPool;
use std::sync::atomic::{AtomicU64, Ordering};

static LOG_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct WorkflowRunRow {
    pub run_id: String,
    pub organization_id: String,
    pub workflow_name: String,
    pub trigger: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowJobRow {
    pub job_id: String,
    pub run_id: String,
    pub name: String,
    pub command: String,
    pub status: String,
    pub lease_expires_at: Option<i64>,
    #[serde(skip_serializing)]
    pub idempotency_key: Option<String>,
    pub repository: String,
    pub source_ref: String,
    pub commit_sha: String,
    #[serde(skip_serializing)]
    pub execution_spec: String,
    pub steps: Vec<JobStepView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JobStepView {
    pub index: u32,
    pub name: String,
    pub status: String,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub exit_code: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct WorkflowJobDbRow {
    job_id: String,
    run_id: String,
    name: String,
    command: String,
    status: String,
    lease_expires_at: i64,
    idempotency_key: String,
    execution_spec: String,
}

impl From<WorkflowJobDbRow> for WorkflowJobRow {
    fn from(row: WorkflowJobDbRow) -> Self {
        Self {
            job_id: row.job_id,
            run_id: row.run_id,
            name: row.name,
            command: row.command,
            status: row.status,
            lease_expires_at: (row.lease_expires_at >= 0).then_some(row.lease_expires_at),
            idempotency_key: (!row.idempotency_key.is_empty()).then_some(row.idempotency_key),
            repository: String::new(),
            source_ref: String::new(),
            commit_sha: String::new(),
            execution_spec: row.execution_spec,
            steps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RunLogRow {
    pub log_id: String,
    pub stream: String,
    pub line: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct JobStepRow {
    pub step_index: i64,
    pub status: String,
    pub started_at: i64,
    pub finished_at: i64,
    pub exit_code: i64,
}

pub async fn list_job_steps(
    pool: &AnyPool,
    organization_id: &str,
    job_id: &str,
) -> ForgeResult<Vec<JobStepRow>> {
    sqlx::query_as::<_, JobStepRow>("SELECT step_index, status, started_at, COALESCE(finished_at, -1) AS finished_at, COALESCE(exit_code, -1) AS exit_code FROM workflow_job_steps WHERE organization_id = ? AND job_id = ? ORDER BY step_index")
        .bind(organization_id).bind(job_id).fetch_all(pool).await.map_err(storage_error)
}

pub async fn report_job_step(
    pool: &AnyPool,
    organization_id: &str,
    runner_id: &str,
    job_id: &str,
    lease_key: &str,
    index: u32,
    finished: bool,
    exit_code: i32,
) -> ForgeResult<bool> {
    let now = unix_now();
    let result = if finished {
        sqlx::query("UPDATE workflow_job_steps SET status = ?, finished_at = ?, exit_code = ? WHERE organization_id = ? AND job_id = ? AND step_index = ? AND status = 'running' AND EXISTS (SELECT 1 FROM workflow_jobs WHERE organization_id = ? AND job_id = ? AND runner_id = ? AND idempotency_key = ? AND status = 'leased' AND lease_expires_at >= ?)")
            .bind(if exit_code == 0 { "completed" } else { "failed" }).bind(now).bind(i64::from(exit_code))
            .bind(organization_id).bind(job_id).bind(i64::from(index)).bind(organization_id).bind(job_id).bind(runner_id).bind(lease_key).bind(now)
            .execute(pool).await
    } else {
        sqlx::query("INSERT INTO workflow_job_steps (organization_id, job_id, step_index, status, started_at) SELECT ?, ?, ?, 'running', ? WHERE EXISTS (SELECT 1 FROM workflow_jobs WHERE organization_id = ? AND job_id = ? AND runner_id = ? AND idempotency_key = ? AND status = 'leased' AND lease_expires_at >= ?) ON CONFLICT (organization_id, job_id, step_index) DO NOTHING")
            .bind(organization_id).bind(job_id).bind(i64::from(index)).bind(now).bind(organization_id).bind(job_id).bind(runner_id).bind(lease_key).bind(now)
            .execute(pool).await
    }.map_err(storage_error)?;
    Ok(result.rows_affected() > 0)
}

pub async fn create_run(
    pool: &AnyPool,
    organization_id: &str,
    run_id: &str,
    project_id: Option<&str>,
    workflow_name: &str,
    trigger: &str,
) -> ForgeResult<()> {
    sqlx::query(
        "INSERT INTO workflow_runs (run_id, organization_id, project_id, workflow_name, trigger, status, created_at)
         VALUES (?, ?, ?, ?, ?, 'queued', ?)",
    )
    .bind(run_id)
    .bind(organization_id)
    .bind(project_id)
    .bind(workflow_name)
    .bind(trigger)
    .bind(unix_now())
    .execute(pool)
    .await
    .map_err(storage_error)?;
    Ok(())
}

pub async fn create_job(
    pool: &AnyPool,
    organization_id: &str,
    run_id: &str,
    job_id: &str,
    name: &str,
    command: &str,
    execution_spec: &str,
) -> ForgeResult<()> {
    sqlx::query(
        "INSERT INTO workflow_jobs (job_id, run_id, organization_id, name, command, status, created_at, execution_spec)
         SELECT ?, run_id, organization_id, ?, ?, 'queued', ?, ? FROM workflow_runs
         WHERE run_id = ? AND organization_id = ?",
    )
    .bind(job_id)
    .bind(name)
    .bind(command)
    .bind(unix_now())
    .bind(execution_spec)
    .bind(run_id)
    .bind(organization_id)
    .execute(pool)
    .await
    .map_err(storage_error)?;
    Ok(())
}

pub async fn create_job_dependency(
    pool: &AnyPool,
    organization_id: &str,
    run_id: &str,
    job_id: &str,
    needs_job_id: &str,
) -> ForgeResult<()> {
    sqlx::query(
        "INSERT INTO workflow_job_dependencies (organization_id, run_id, job_id, needs_job_id)
         VALUES (?, ?, ?, ?)",
    )
    .bind(organization_id)
    .bind(run_id)
    .bind(job_id)
    .bind(needs_job_id)
    .execute(pool)
    .await
    .map_err(storage_error)?;
    Ok(())
}

pub async fn list_runs_for_org(
    pool: &AnyPool,
    organization_id: &str,
    limit: i64,
) -> ForgeResult<Vec<WorkflowRunRow>> {
    sqlx::query_as::<_, WorkflowRunRow>(
        "SELECT run_id, organization_id, workflow_name, trigger, status, created_at
         FROM workflow_runs WHERE organization_id = ? ORDER BY created_at DESC LIMIT ?",
    )
    .bind(organization_id)
    .bind(limit.clamp(1, 200))
    .fetch_all(pool)
    .await
    .map_err(storage_error)
}

pub async fn find_run_for_org(
    pool: &AnyPool,
    organization_id: &str,
    run_id: &str,
) -> ForgeResult<Option<WorkflowRunRow>> {
    sqlx::query_as::<_, WorkflowRunRow>(
        "SELECT run_id, organization_id, workflow_name, trigger, status, created_at
         FROM workflow_runs WHERE organization_id = ? AND run_id = ?",
    )
    .bind(organization_id)
    .bind(run_id)
    .fetch_optional(pool)
    .await
    .map_err(storage_error)
}

pub async fn list_jobs_for_run(
    pool: &AnyPool,
    organization_id: &str,
    run_id: &str,
) -> ForgeResult<Vec<WorkflowJobRow>> {
    let rows = sqlx::query_as::<_, WorkflowJobDbRow>(
        "SELECT job_id, run_id, name, command, status, COALESCE(lease_expires_at, -1), COALESCE(idempotency_key, ''), execution_spec
         FROM workflow_jobs WHERE organization_id = ? AND run_id = ? ORDER BY created_at",
    )
    .bind(organization_id)
    .bind(run_id)
    .fetch_all(pool)
    .await
    .map_err(storage_error)?;
    Ok(rows.into_iter().map(Into::into).collect())
}

pub async fn claim_next_job(
    pool: &AnyPool,
    organization_id: &str,
    runner_id: &str,
    lease_ttl_secs: u64,
    idempotency_key: &str,
) -> ForgeResult<Option<WorkflowJobRow>> {
    let now = unix_now();
    let expires_at = now.saturating_add(lease_ttl_secs as i64);
    let mut transaction = pool.begin().await.map_err(storage_error)?;
    let reserved = sqlx::query(
        "UPDATE runners SET active_jobs = active_jobs + 1
         WHERE id = ? AND organization_id = ? AND active_jobs < max_concurrent_jobs",
    )
    .bind(runner_id)
    .bind(organization_id)
    .execute(&mut *transaction)
    .await
    .map_err(storage_error)?;
    if reserved.rows_affected() == 0 {
        transaction.commit().await.map_err(storage_error)?;
        return Ok(None);
    }
    let claimed = sqlx::query_as::<_, WorkflowJobDbRow>(
        "UPDATE workflow_jobs
         SET status = 'leased', runner_id = ?, lease_expires_at = ?, idempotency_key = ?
         WHERE job_id = (
           SELECT j.job_id FROM workflow_jobs j
           WHERE j.organization_id = ? AND j.status = 'queued'
             AND NOT EXISTS (
               SELECT 1 FROM workflow_job_dependencies d
               JOIN workflow_jobs prerequisite ON prerequisite.organization_id = d.organization_id
                 AND prerequisite.job_id = d.needs_job_id
               WHERE d.organization_id = j.organization_id AND d.run_id = j.run_id
                 AND d.job_id = j.job_id AND prerequisite.status <> 'completed'
             )
           ORDER BY j.created_at, j.job_id LIMIT 1
         ) AND organization_id = ? AND status = 'queued'
         RETURNING job_id, run_id, name, command, status,
           COALESCE(lease_expires_at, -1) AS lease_expires_at,
           COALESCE(idempotency_key, '') AS idempotency_key, execution_spec",
    )
    .bind(runner_id)
    .bind(expires_at)
    .bind(idempotency_key)
    .bind(organization_id)
    .bind(organization_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(storage_error)?;
    let mut claimed: Option<WorkflowJobRow> = claimed.map(Into::into);
    if let Some(job) = claimed.as_mut() {
        let run_id = job.run_id.clone();
        let context: (String, String, String) = sqlx::query_as(
            "SELECT repository, source_ref, commit_sha FROM workflow_runs WHERE organization_id = ? AND run_id = ?",
        ).bind(organization_id).bind(&run_id).fetch_one(&mut *transaction).await.map_err(storage_error)?;
        job.repository = context.0;
        job.source_ref = context.1;
        job.commit_sha = context.2;
        sqlx::query(
            "UPDATE workflow_runs SET status = 'running' WHERE run_id = ? AND organization_id = ?",
        )
        .bind(&run_id)
        .bind(organization_id)
        .execute(&mut *transaction)
        .await
        .map_err(storage_error)?;
    } else {
        sqlx::query("UPDATE runners SET active_jobs = CASE WHEN active_jobs > 0 THEN active_jobs - 1 ELSE 0 END WHERE id = ? AND organization_id = ?")
            .bind(runner_id)
            .bind(organization_id)
            .execute(&mut *transaction)
            .await
            .map_err(storage_error)?;
    }
    transaction.commit().await.map_err(storage_error)?;
    Ok(claimed)
}

pub async fn renew_job_lease(
    pool: &AnyPool,
    organization_id: &str,
    runner_id: &str,
    job_id: &str,
    idempotency_key: &str,
    extend_secs: u64,
) -> ForgeResult<bool> {
    let result = sqlx::query(
        "UPDATE workflow_jobs SET lease_expires_at = ?
         WHERE organization_id = ? AND job_id = ? AND runner_id = ? AND status = 'leased'
           AND idempotency_key = ? AND lease_expires_at > ?",
    )
    .bind(unix_now().saturating_add(extend_secs as i64))
    .bind(organization_id)
    .bind(job_id)
    .bind(runner_id)
    .bind(idempotency_key)
    .bind(unix_now())
    .execute(pool)
    .await
    .map_err(storage_error)?;
    Ok(result.rows_affected() > 0)
}

pub async fn complete_job(
    pool: &AnyPool,
    organization_id: &str,
    runner_id: &str,
    job_id: &str,
    idempotency_key: &str,
    exit_code: i32,
) -> ForgeResult<bool> {
    let state = if exit_code == 0 {
        "completed"
    } else {
        "failed"
    };
    let mut transaction = pool.begin().await.map_err(storage_error)?;
    let result = sqlx::query(
        "UPDATE workflow_jobs SET status = ?, exit_code = ?, lease_expires_at = NULL
         WHERE organization_id = ? AND job_id = ? AND runner_id = ? AND status = 'leased'
           AND idempotency_key = ?",
    )
    .bind(state)
    .bind(exit_code)
    .bind(organization_id)
    .bind(job_id)
    .bind(runner_id)
    .bind(idempotency_key)
    .execute(&mut *transaction)
    .await
    .map_err(storage_error)?;
    if result.rows_affected() == 0 {
        let current: Option<(String, String)> = sqlx::query_as(
            "SELECT status, COALESCE(idempotency_key, '') FROM workflow_jobs
             WHERE organization_id = ? AND job_id = ? AND runner_id = ?",
        )
        .bind(organization_id)
        .bind(job_id)
        .bind(runner_id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(storage_error)?;
        let already_completed =
            current.is_some_and(|(status, key)| status == state && key == idempotency_key);
        transaction.commit().await.map_err(storage_error)?;
        return Ok(already_completed);
    }
    sqlx::query("UPDATE runners SET active_jobs = CASE WHEN active_jobs > 0 THEN active_jobs - 1 ELSE 0 END WHERE id = ? AND organization_id = ?")
        .bind(runner_id)
        .bind(organization_id)
        .execute(&mut *transaction)
        .await
        .map_err(storage_error)?;
    let run_id_for_resolution: Option<String> = sqlx::query_scalar(
        "SELECT run_id FROM workflow_jobs WHERE organization_id = ? AND job_id = ?",
    )
    .bind(organization_id)
    .bind(job_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(storage_error)?;
    if let Some(run_id) = &run_id_for_resolution {
        loop {
            let skipped = sqlx::query(
            "UPDATE workflow_jobs SET status = 'skipped' WHERE organization_id = ? AND run_id = ? AND status = 'queued'
             AND EXISTS (SELECT 1 FROM workflow_job_dependencies d JOIN workflow_jobs prerequisite
               ON prerequisite.organization_id = d.organization_id AND prerequisite.job_id = d.needs_job_id
               WHERE d.organization_id = workflow_jobs.organization_id AND d.run_id = workflow_jobs.run_id
                 AND d.job_id = workflow_jobs.job_id AND prerequisite.status IN ('failed', 'skipped'))",
        ).bind(organization_id).bind(run_id).execute(&mut *transaction).await.map_err(storage_error)?;
            if skipped.rows_affected() == 0 {
                break;
            }
        }
    }
    let run: Option<String> = sqlx::query_scalar(
        "SELECT run_id FROM workflow_jobs WHERE organization_id = ? AND job_id = ?",
    )
    .bind(organization_id)
    .bind(job_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(storage_error)?;
    if let Some(run_id) = run {
        let counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT
               SUM(CASE WHEN status IN ('queued', 'leased') THEN 1 ELSE 0 END),
               SUM(CASE WHEN status = 'failed' THEN 1 ELSE 0 END),
               SUM(CASE WHEN status = 'unknown' THEN 1 ELSE 0 END)
             FROM workflow_jobs WHERE organization_id = ? AND run_id = ?",
        )
        .bind(organization_id)
        .bind(&run_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(storage_error)?;
        if counts.0 == 0 {
            let run_status = if counts.2 > 0 {
                "unknown"
            } else if counts.1 > 0 {
                "failed"
            } else {
                "completed"
            };
            sqlx::query(
                "UPDATE workflow_runs SET status = ? WHERE run_id = ? AND organization_id = ?",
            )
            .bind(run_status)
            .bind(run_id)
            .bind(organization_id)
            .execute(&mut *transaction)
            .await
            .map_err(storage_error)?;
        }
    }
    transaction.commit().await.map_err(storage_error)?;
    Ok(true)
}

/// Expired leases become `unknown` and require an explicit operator or policy
/// decision; the scheduler never silently replays a possibly completed job.
pub async fn mark_expired_jobs_unknown(pool: &AnyPool) -> ForgeResult<u64> {
    let now = unix_now();
    let mut transaction = pool.begin().await.map_err(storage_error)?;
    sqlx::query(
        "UPDATE workflow_runs SET status = 'unknown'
         WHERE run_id IN (SELECT run_id FROM workflow_jobs
           WHERE status = 'leased' AND lease_expires_at <= ?)",
    )
    .bind(now)
    .execute(&mut *transaction)
    .await
    .map_err(storage_error)?;
    let result = sqlx::query(
        "UPDATE workflow_jobs SET status = 'unknown', lease_expires_at = NULL
         WHERE status = 'leased' AND lease_expires_at <= ?",
    )
    .bind(now)
    .execute(&mut *transaction)
    .await
    .map_err(storage_error)?;
    loop {
        let unresolved = sqlx::query(
            "UPDATE workflow_jobs SET status = 'unknown' WHERE status = 'queued'
             AND EXISTS (SELECT 1 FROM workflow_job_dependencies d JOIN workflow_jobs prerequisite
               ON prerequisite.organization_id = d.organization_id AND prerequisite.job_id = d.needs_job_id
               WHERE d.organization_id = workflow_jobs.organization_id AND d.run_id = workflow_jobs.run_id
                 AND d.job_id = workflow_jobs.job_id AND prerequisite.status = 'unknown')",
        )
        .execute(&mut *transaction)
        .await
        .map_err(storage_error)?;
        if unresolved.rows_affected() == 0 {
            break;
        }
    }
    sqlx::query(
        "UPDATE runners SET active_jobs = (SELECT COUNT(*) FROM workflow_jobs
         WHERE workflow_jobs.runner_id = runners.id AND workflow_jobs.status = 'leased')",
    )
    .execute(&mut *transaction)
    .await
    .map_err(storage_error)?;
    transaction.commit().await.map_err(storage_error)?;
    Ok(result.rows_affected())
}

pub async fn reconcile_runner_job_counts(pool: &AnyPool) -> ForgeResult<()> {
    sqlx::query(
        "UPDATE runners SET active_jobs = (SELECT COUNT(*) FROM workflow_jobs
         WHERE workflow_jobs.runner_id = runners.id AND workflow_jobs.status = 'leased')",
    )
    .execute(pool)
    .await
    .map_err(storage_error)?;
    Ok(())
}

pub async fn append_run_log(
    pool: &AnyPool,
    organization_id: &str,
    runner_id: &str,
    run_id: &str,
    stream: &str,
    line: &str,
) -> ForgeResult<bool> {
    let id = format!(
        "log_{}_{}",
        unique_nanos(),
        LOG_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let result = sqlx::query(
        "INSERT INTO run_logs (log_id, run_id, organization_id, stream, line, created_at)
         SELECT ?, r.run_id, r.organization_id, ?, ?, ? FROM workflow_runs r
         WHERE r.run_id = ? AND r.organization_id = ? AND EXISTS (
           SELECT 1 FROM workflow_jobs j WHERE j.run_id = r.run_id AND j.organization_id = r.organization_id
             AND j.runner_id = ? AND j.status = 'leased'
         )",
    )
    .bind(id)
    .bind(stream)
    .bind(line)
    .bind(unix_now())
    .bind(run_id)
    .bind(organization_id)
    .bind(runner_id)
    .execute(pool)
    .await
    .map_err(storage_error)?;
    Ok(result.rows_affected() > 0)
}

pub async fn list_run_logs(
    pool: &AnyPool,
    organization_id: &str,
    run_id: &str,
    after: Option<&str>,
    limit: i64,
) -> ForgeResult<Vec<RunLogRow>> {
    let rows = sqlx::query_as::<_, RunLogRow>(
        "SELECT log_id, stream, line, created_at FROM run_logs
         WHERE organization_id = ? AND run_id = ? AND (? IS NULL OR log_id > ?)
         ORDER BY created_at, log_id LIMIT ?",
    )
    .bind(organization_id)
    .bind(run_id)
    .bind(after)
    .bind(after)
    .bind(limit.clamp(1, 10_000))
    .fetch_all(pool)
    .await
    .map_err(storage_error)?;
    Ok(rows)
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn unique_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
}

fn storage_error(error: sqlx::Error) -> forge_core::ForgeError {
    forge_core::ForgeError::Storage(error.to_string())
}

#[cfg(test)]
mod step_tests {
    use super::*;

    #[tokio::test]
    async fn step_reports_require_current_lease_and_preserve_completion() {
        sqlx::any::install_default_drivers();
        let pool = sqlx::any::AnyPoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let pool = &pool;
        sqlx::query("INSERT INTO organizations (id, slug, name, created_at) VALUES ('org', 'org', 'Org', '0')").execute(pool).await.unwrap();
        create_run(pool, "org", "run", None, "build", "push")
            .await
            .unwrap();
        create_job(pool, "org", "run", "job", "build", "echo ok", "")
            .await
            .unwrap();
        sqlx::query("UPDATE workflow_jobs SET status = 'leased', runner_id = 'runner', idempotency_key = 'lease', lease_expires_at = ? WHERE job_id = 'job'").bind(unix_now() + 60).execute(pool).await.unwrap();
        assert!(
            !report_job_step(pool, "org", "runner", "job", "stale", 0, false, 0)
                .await
                .unwrap()
        );
        assert!(
            report_job_step(pool, "org", "runner", "job", "lease", 0, false, 0)
                .await
                .unwrap()
        );
        assert!(
            !report_job_step(pool, "org", "other", "job", "lease", 0, true, 0)
                .await
                .unwrap()
        );
        assert!(
            report_job_step(pool, "org", "runner", "job", "lease", 0, true, 1)
                .await
                .unwrap()
        );
        assert!(
            !report_job_step(pool, "org", "runner", "job", "lease", 0, true, 0)
                .await
                .unwrap()
        );
        let steps = list_job_steps(pool, "org", "job").await.unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].status, "failed");
        assert_eq!(steps[0].exit_code, 1);
    }
}
