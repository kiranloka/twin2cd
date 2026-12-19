CREATE TABLE IF NOT EXISTS workflow_job_steps (
    organization_id TEXT NOT NULL,
    job_id TEXT NOT NULL,
    step_index INTEGER NOT NULL,
    status TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    exit_code INTEGER,
    PRIMARY KEY (organization_id, job_id, step_index),
    FOREIGN KEY (job_id) REFERENCES workflow_jobs(job_id)
);
