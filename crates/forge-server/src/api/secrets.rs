use crate::{
    auth::{require_permission, AuthContext},
    state::AppState,
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get},
    Extension, Json, Router,
};
use forge_storage::Permission;
use serde::{Deserialize, Serialize};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/secrets", get(list_secrets).put(set_secret))
        .route(
            "/api/v1/project-secrets",
            get(list_project_secrets).post(set_project_secret),
        )
        .route(
            "/api/v1/project-secrets/{name}",
            delete(delete_project_secret),
        )
}

#[derive(Deserialize)]
struct ProjectQuery {
    project_id: String,
}

#[derive(Deserialize)]
struct ProjectSecretRequest {
    project_id: String,
    name: String,
    value: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct ProjectSecret {
    name: String,
    updated_at: i64,
}

async fn authorize_project(
    state: &AppState,
    auth: &AuthContext,
    project: &str,
) -> Result<(), StatusCode> {
    if !require_permission(auth.role, Permission::ManageSecrets) {
        return Err(StatusCode::FORBIDDEN);
    }
    if !forge_storage::repos::projects::belongs_to_org(
        state.storage.pool(),
        &auth.organization_id,
        project,
    )
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(())
}

async fn list_project_secrets(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Query(query): Query<ProjectQuery>,
) -> Result<Json<Vec<ProjectSecret>>, StatusCode> {
    authorize_project(&state, &auth, &query.project_id).await?;
    let rows = sqlx::query_as::<_, ProjectSecret>("SELECT name, updated_at FROM project_secrets WHERE organization_id = ? AND project_id = ? ORDER BY name")
        .bind(&auth.organization_id).bind(&query.project_id).fetch_all(state.storage.pool()).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

async fn set_project_secret(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(body): Json<ProjectSecretRequest>,
) -> Result<StatusCode, StatusCode> {
    authorize_project(&state, &auth, &body.project_id).await?;
    if body.name.is_empty()
        || body.name.len() > 128
        || !body
            .name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        || body.value.is_empty()
        || body.value.contains(['\n', '\r'])
        || body.value.len() > 65_536
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let ciphertext = crate::secret_crypto::encrypt(
        &auth.organization_id,
        &body.project_id,
        &body.name,
        &body.value,
    )
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    sqlx::query("INSERT INTO project_secrets (organization_id, project_id, name, ciphertext, updated_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT (organization_id, project_id, name) DO UPDATE SET ciphertext = excluded.ciphertext, updated_at = excluded.updated_at")
        .bind(&auth.organization_id).bind(&body.project_id).bind(&body.name).bind(ciphertext).bind(now).execute(state.storage.pool()).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = forge_storage::repos::audit::write(
        state.storage.pool(),
        &auth.organization_id,
        Some(&auth.token_id),
        "project_secret.set",
        &body.project_id,
        None,
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_project_secret(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(name): Path<String>,
    Query(query): Query<ProjectQuery>,
) -> Result<StatusCode, StatusCode> {
    authorize_project(&state, &auth, &query.project_id).await?;
    let result = sqlx::query(
        "DELETE FROM project_secrets WHERE organization_id = ? AND project_id = ? AND name = ?",
    )
    .bind(&auth.organization_id)
    .bind(&query.project_id)
    .bind(name)
    .execute(state.storage.pool())
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    let _ = forge_storage::repos::audit::write(
        state.storage.pool(),
        &auth.organization_id,
        Some(&auth.token_id),
        "project_secret.delete",
        &query.project_id,
        None,
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
struct SecretNames {
    names: Vec<String>,
}

async fn list_secrets(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
) -> Result<Json<SecretNames>, StatusCode> {
    if !require_permission(auth.role, Permission::ManageSecrets) {
        return Err(StatusCode::FORBIDDEN);
    }
    let manager = state.engine_for_org(&auth.organization_id).secrets();
    Ok(Json(SecretNames {
        names: manager.names(),
    }))
}

#[derive(Debug, Deserialize)]
struct SetSecretRequest {
    name: String,
    value: String,
}

#[derive(Debug, Serialize)]
struct SecretSetResponse {
    name: String,
    stored: bool,
}

async fn set_secret(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(body): Json<SetSecretRequest>,
) -> Result<(StatusCode, Json<SecretSetResponse>), StatusCode> {
    if !require_permission(auth.role, Permission::ManageSecrets) {
        return Err(StatusCode::FORBIDDEN);
    }
    let valid_name = !body.name.is_empty()
        && body.name.len() <= 128
        && body
            .name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    if !valid_name || body.value.len() > 65_536 {
        return Err(StatusCode::BAD_REQUEST);
    }
    state
        .engine_for_org(&auth.organization_id)
        .secrets()
        .set(body.name.clone(), body.value);
    Ok((
        StatusCode::OK,
        Json(SecretSetResponse {
            name: body.name,
            stored: true,
        }),
    ))
}
