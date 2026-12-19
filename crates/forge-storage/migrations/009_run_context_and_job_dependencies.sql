ALTER TABLE workflow_runs ADD COLUMN repository TEXT NOT NULL DEFAULT '';
ALTER TABLE workflow_runs ADD COLUMN source_ref TEXT NOT NULL DEFAULT '';
ALTER TABLE workflow_runs ADD COLUMN commit_sha TEXT NOT NULL DEFAULT '';
ALTER TABLE workflow_runs ADD COLUMN source_actor TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS workflow_job_dependencies (
    organization_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    job_id TEXT NOT NULL,
    needs_job_id TEXT NOT NULL,
    PRIMARY KEY (organization_id, job_id, needs_job_id),
    FOREIGN KEY (run_id) REFERENCES workflow_runs(run_id),
    FOREIGN KEY (job_id) REFERENCES workflow_jobs(job_id),
    FOREIGN KEY (needs_job_id) REFERENCES workflow_jobs(job_id)
);
CREATE INDEX IF NOT EXISTS idx_job_dependencies_prerequisite
    ON workflow_job_dependencies (organization_id, run_id, needs_job_id);
