CREATE TABLE IF NOT EXISTS project_secrets (
    organization_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    name TEXT NOT NULL,
    ciphertext TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (organization_id, project_id, name),
    FOREIGN KEY (project_id) REFERENCES projects(id)
);
