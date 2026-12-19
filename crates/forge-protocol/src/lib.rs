//! Controller ↔ runner control messages (JSON today; gRPC/protobuf in Milestone 3).

use forge_common::{JobId, RunnerId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod v1 {
    tonic::include_proto!("forge.protocol.v1");
}

pub const DEFAULT_HEARTBEAT_INTERVAL_SECS: u64 = 15;
pub const DEFAULT_JOB_LEASE_TTL_SECS: u64 = 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerRegistration {
    pub runner_id: RunnerId,
    pub name: String,
    pub platform: String,
    pub architecture: String,
    pub labels: Vec<String>,
    pub executors: Vec<String>,
    pub capacity: RunnerCapacity,
}

/// Workflow template sent to an authenticated runner. Secret expressions remain
/// unresolved until they are evaluated on the runner host.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JobExecutionSpec {
    #[serde(default)]
    pub workflow_env: BTreeMap<String, String>,
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    #[serde(default)]
    pub job_env: BTreeMap<String, String>,
    #[serde(default)]
    pub steps: Vec<WorkflowStep>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkflowStep {
    pub name: String,
    #[serde(default)]
    pub run: Option<String>,
    #[serde(default)]
    pub uses: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub timeout_minutes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerCapacity {
    pub cpu: u32,
    pub memory_mb: u32,
    pub max_concurrent_jobs: u32,
}

impl Default for RunnerCapacity {
    fn default() -> Self {
        Self {
            cpu: 1,
            memory_mb: 1024,
            max_concurrent_jobs: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerHeartbeat {
    pub runner_id: RunnerId,
    pub sent_at: String,
    pub active_jobs: u32,
    pub status: ConnectionStatus,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    Idle,
    Busy,
    Draining,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobAssignment {
    pub job_id: JobId,
    pub run_id: String,
    pub lease_ttl_secs: u64,
    pub idempotency_key: String,
    pub name: String,
    pub command: String,
    pub repository: String,
    pub source_ref: String,
    pub commit_sha: String,
    #[serde(default)]
    pub execution_spec: JobExecutionSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobLeaseRenewal {
    pub job_id: JobId,
    pub runner_id: RunnerId,
    pub extend_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobCompletionReport {
    pub job_id: JobId,
    pub runner_id: RunnerId,
    pub exit_code: i32,
    pub idempotency_key: String,
}
