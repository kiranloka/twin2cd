use crate::state::AppState;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Extension, Json, Router,
};
use forge_storage::repos::webhooks::{self, WebhookDeliveryRow};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/hooks/github", post(receive_github_webhook))
        .layer(DefaultBodyLimit::max(1_048_576))
}

pub fn protected_routes() -> Router<AppState> {
    Router::new().route("/api/v1/webhooks/deliveries", get(list_deliveries))
}

#[derive(Serialize)]
struct DeliveryAccepted {
    accepted: bool,
    duplicate: bool,
}

async fn receive_github_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<DeliveryAccepted>), StatusCode> {
    let secret = std::env::var("FORGE_GITHUB_WEBHOOK_SECRET")
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let signature = headers
        .get("x-hub-signature-256")
        .and_then(|value| value.to_str().ok())
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if !verify_signature(&secret, signature, &body) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let event = headers
        .get("x-github-event")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .ok_or(StatusCode::BAD_REQUEST)?;
    let delivery_id = headers
        .get("x-github-delivery")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 128)
        .ok_or(StatusCode::BAD_REQUEST)?;
    let payload: serde_json::Value =
        serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if !payload.is_object() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let payload_json = serde_json::to_string(&payload).map_err(|_| StatusCode::BAD_REQUEST)?;
    let organization_id =
        std::env::var("FORGE_GITHUB_ORGANIZATION_ID").unwrap_or_else(|_| "org_default".into());
    let inserted = if event == "push" {
        let repository = payload
            .pointer("/repository/full_name")
            .and_then(|v| v.as_str())
            .ok_or(StatusCode::BAD_REQUEST)?;
        let source_ref = payload.get("ref").and_then(|v| v.as_str()).unwrap_or("");
        let Some(branch) = source_ref.strip_prefix("refs/heads/") else {
            return record_unqueued_push(
                &state,
                &organization_id,
                delivery_id,
                &payload_json,
                "Push is not a branch update",
            )
            .await;
        };
        let deleted = payload
            .get("deleted")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let commit_sha = payload.get("after").and_then(|v| v.as_str()).unwrap_or("");
        if !deleted && !valid_commit_sha(commit_sha) {
            return record_unqueued_push(
                &state,
                &organization_id,
                delivery_id,
                &payload_json,
                "Push has an invalid commit SHA",
            )
            .await;
        }
        let source_actor = payload
            .pointer("/sender/login")
            .and_then(|v| v.as_str())
            .or_else(|| payload.pointer("/pusher/name").and_then(|v| v.as_str()))
            .unwrap_or("");
        let workflows: Vec<(String, String)> = sqlx::query_as(
            "SELECT w.project_id, w.yaml FROM workflow_definitions w
             JOIN projects p ON p.id = w.project_id AND p.organization_id = w.organization_id
             WHERE w.organization_id = ? AND lower(p.repository) = lower(?)",
        )
        .bind(&organization_id)
        .bind(repository)
        .fetch_all(state.storage.pool())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let unique_projects: std::collections::HashSet<_> =
            workflows.iter().map(|row| row.0.as_str()).collect();
        if unique_projects.len() > 1 {
            // Never fan a repository event into multiple tenants/projects due to an ambiguous mapping.
            return record_unqueued_push(
                &state,
                &organization_id,
                delivery_id,
                &payload_json,
                "Repository matches multiple projects",
            )
            .await;
        }
        let mut compiled_workflows = Vec::new();
        if !deleted {
            for (project_id, yaml) in workflows {
                let Ok(document) = forge_workflow::WorkflowParser::parse_str(&yaml) else {
                    continue;
                };
                if !forge_workflow::matches_push(&document, branch) {
                    continue;
                }
                let Ok(compiled) = forge_workflow::WorkflowCompiler::compile(document) else {
                    continue;
                };
                let jobs = compiled
                    .graph
                    .order
                    .iter()
                    .filter_map(|job_id| {
                        let spec = compiled.document.jobs.get(job_id)?;
                        let command = spec
                            .steps
                            .iter()
                            .filter_map(|step| step.run.as_deref())
                            .collect::<Vec<_>>()
                            .join("\n");
                        let execution_spec = forge_protocol::JobExecutionSpec {
                            workflow_env: compiled.document.environment.clone(),
                            variables: compiled.document.variables.clone(),
                            job_env: spec.env.clone(),
                            steps: spec
                                .steps
                                .iter()
                                .map(|step| forge_protocol::WorkflowStep {
                                    name: step.name.clone(),
                                    run: step.run.clone(),
                                    uses: step.uses.clone(),
                                    env: step.env.clone(),
                                    timeout_minutes: step.timeout_minutes,
                                })
                                .collect(),
                        };
                        Some(webhooks::PushJob {
                            key: job_id.clone(),
                            name: spec.name.clone(),
                            command,
                            needs: spec.needs.clone(),
                            execution_spec: serde_json::to_string(&execution_spec)
                                .unwrap_or_default(),
                        })
                    })
                    .collect::<Vec<_>>();
                compiled_workflows.push((project_id, compiled.document.name, jobs));
            }
        }
        let rows: Vec<_> = compiled_workflows
            .iter()
            .map(|(project_id, name, jobs)| webhooks::PushWorkflow {
                project_id,
                workflow_name: name,
                jobs,
                repository,
                source_ref,
                commit_sha,
                source_actor,
            })
            .collect();
        webhooks::record_push_and_queue(
            state.storage.pool(),
            &organization_id,
            delivery_id,
            &payload_json,
            &rows,
            if deleted {
                "Branch was deleted"
            } else {
                "No workflows matched this push"
            },
        )
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else {
        webhooks::record_delivery(
            state.storage.pool(),
            &organization_id,
            delivery_id,
            event,
            &payload_json,
            "Event type is not supported for automatic runs",
        )
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    };
    Ok((
        if inserted {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        },
        Json(DeliveryAccepted {
            accepted: true,
            duplicate: !inserted,
        }),
    ))
}

fn valid_commit_sha(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

async fn record_unqueued_push(
    state: &AppState,
    organization_id: &str,
    delivery_id: &str,
    payload_json: &str,
    detail: &str,
) -> Result<(StatusCode, Json<DeliveryAccepted>), StatusCode> {
    let inserted = webhooks::record_delivery(
        state.storage.pool(),
        organization_id,
        delivery_id,
        "push",
        payload_json,
        detail,
    )
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        if inserted {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        },
        Json(DeliveryAccepted {
            accepted: true,
            duplicate: !inserted,
        }),
    ))
}

async fn list_deliveries(
    State(state): State<AppState>,
    Extension(auth): Extension<crate::auth::AuthContext>,
) -> Result<Json<Vec<WebhookDeliveryRow>>, StatusCode> {
    if !crate::auth::require_permission(auth.role, forge_storage::Permission::ReadOrganization) {
        return Err(StatusCode::FORBIDDEN);
    }
    let deliveries = webhooks::list_for_org(state.storage.pool(), &auth.organization_id, 50)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(deliveries))
}

fn verify_signature(secret: &str, signature: &str, body: &[u8]) -> bool {
    let Some(encoded) = signature.strip_prefix("sha256=") else {
        return false;
    };
    let Ok(provided) = hex::decode(encoded) else {
        return false;
    };
    if provided.len() != 32 {
        return false;
    }

    const BLOCK_SIZE: usize = 64;
    let mut key = [0_u8; BLOCK_SIZE];
    let secret = secret.as_bytes();
    if secret.len() > BLOCK_SIZE {
        key[..32].copy_from_slice(&Sha256::digest(secret));
    } else {
        key[..secret.len()].copy_from_slice(secret);
    }
    let mut inner_pad = [0x36_u8; BLOCK_SIZE];
    let mut outer_pad = [0x5c_u8; BLOCK_SIZE];
    for (index, byte) in key.iter().enumerate() {
        inner_pad[index] ^= byte;
        outer_pad[index] ^= byte;
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(body);
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner.finalize());
    let expected = outer.finalize();

    expected
        .iter()
        .zip(provided.iter())
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}
