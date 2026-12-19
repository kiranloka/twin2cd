use forge_protocol::v1::JobAssignment;
use forge_protocol::v1::{
    runner_control_client::RunnerControlClient, runner_frame, ControllerFrame, JobCompletionReport,
    JobLeaseRenewal, JobStepReport, RunnerFrame, RunnerHeartbeat, RunnerRegistration,
};
use forge_protocol::JobExecutionSpec;
use forge_workflow::{evaluate_template, ExpressionContext};
use std::{collections::BTreeMap, io, path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::mpsc,
    task::JoinHandle,
    time,
};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{metadata::MetadataValue, Request};
use tracing::{error, info, warn};

pub async fn run() {
    let runner_id = std::env::var("FORGE_RUNNER_ID").unwrap_or_else(|_| "local-runner".into());
    let token = std::env::var("FORGE_RUNNER_TOKEN").unwrap_or_default();
    let endpoint = std::env::var("FORGE_CONTROLLER_GRPC_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8081".into());
    if token.is_empty() {
        error!("FORGE_RUNNER_TOKEN is required; register this runner first");
        return;
    }
    loop {
        if let Err(error) = connect_and_run(&endpoint, &token, &runner_id).await {
            warn!(%error, "runner stream ended; reconnecting");
        }
        time::sleep(Duration::from_secs(2)).await;
    }
}

async fn connect_and_run(
    endpoint: &str,
    token: &str,
    runner_id: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let uri: tonic::codegen::http::Uri = endpoint.parse()?;
    let mut channel = tonic::transport::Endpoint::from_shared(endpoint.to_owned())?;
    if uri.scheme_str() == Some("https") {
        let mut tls = tonic::transport::ClientTlsConfig::new().with_webpki_roots();
        if let Ok(path) = std::env::var("FORGE_GRPC_CA_CERT") {
            tls = tls.ca_certificate(tonic::transport::Certificate::from_pem(
                tokio::fs::read(path).await?,
            ));
        }
        channel = channel.tls_config(tls)?;
    } else if uri.scheme_str() != Some("http")
        || (!matches!(uri.host(), Some("127.0.0.1" | "localhost" | "[::1]"))
            && std::env::var("FORGE_RUNNER_ALLOW_INSECURE").as_deref() != Ok("1"))
    {
        return Err("HTTPS is required for non-local runner connections".into());
    }
    let mut client = RunnerControlClient::new(channel.connect().await?);
    let (sender, receiver) = mpsc::channel(32);
    let mut request = Request::new(ReceiverStream::new(receiver));
    request.metadata_mut().insert(
        "authorization",
        MetadataValue::try_from(format!("Bearer {token}"))?,
    );
    sender.send(registration_frame(runner_id)).await?;
    let response = client.stream(request).await?;
    info!(runner_id, "connected to Forge controller");
    let mut inbound = response.into_inner();
    let mut heartbeat = time::interval(Duration::from_secs(10));
    let mut active: Option<JoinHandle<_>> = None;
    let mut active_assignment = None;
    loop {
        tokio::select! {
            frame = inbound.message() => {
                let Some(frame) = frame? else { break };
                if let Some(ControllerFrame { payload: Some(forge_protocol::v1::controller_frame::Payload::Assignment(assignment)) }) = Some(frame) {
                    if active.is_some() { continue; }
                    let task_assignment = assignment.clone();
                    let task_sender = sender.clone();
                    active_assignment = Some(assignment);
                    active = Some(tokio::spawn(async move {
                        let exit_code = execute_command(&task_assignment, task_sender).await;
                        (task_assignment, exit_code)
                    }));
                }
            }
            _ = heartbeat.tick() => {
                sender.send(RunnerFrame { payload: Some(runner_frame::Payload::Heartbeat(RunnerHeartbeat { active_jobs: if active.is_some() { 1 } else { 0 }, status: if active.is_some() { "busy" } else { "idle" }.into() })) }).await?;
                if let Some(assignment) = active_assignment.as_ref() {
                    sender.send(RunnerFrame { payload: Some(runner_frame::Payload::LeaseRenewal(JobLeaseRenewal {
                        job_id: assignment.job_id.clone(), idempotency_key: assignment.idempotency_key.clone(), extend_secs: assignment.lease_ttl_secs,
                    })) }).await?;
                }
            }
            result = async { active.as_mut().expect("active task selected").await }, if active.is_some() => {
                active = None;
                let (assignment, exit_code) = result?;
                sender.send(RunnerFrame { payload: Some(runner_frame::Payload::Completion(JobCompletionReport {
                    job_id: assignment.job_id, idempotency_key: assignment.idempotency_key, exit_code,
                })) }).await?;
                active_assignment = None;
            }
        }
    }
    Ok(())
}

async fn execute_command(assignment: &JobAssignment, sender: mpsc::Sender<RunnerFrame>) -> i32 {
    let spec = if assignment.execution_spec_json.is_empty() {
        JobExecutionSpec::default()
    } else {
        match serde_json::from_str::<JobExecutionSpec>(&assignment.execution_spec_json) {
            Ok(spec) => spec,
            Err(error) => {
                let _ = send_log(
                    &sender,
                    &assignment.run_id,
                    "stderr",
                    &format!("invalid execution spec: {error}"),
                )
                .await;
                return 1;
            }
        }
    };
    let has_step_commands = spec
        .steps
        .iter()
        .any(|step| step.run.is_some() || step.uses.is_some());
    if !has_step_commands && assignment.command.trim().is_empty() {
        let _ = send_log(
            &sender,
            &assignment.run_id,
            "stderr",
            "Job has no executable shell steps",
        )
        .await;
        return 1;
    }
    let workspace = match prepare_workspace(assignment, &sender).await {
        Ok(workspace) => workspace,
        Err(()) => return 1,
    };
    let mut secrets = BTreeMap::new();
    for (key, value) in std::env::vars() {
        if let Some(name) = key.strip_prefix("FORGE_SECRET_") {
            if !name.is_empty() {
                secrets.insert(name.to_owned(), value);
            }
        }
    }
    if let Ok(token) = std::env::var("FORGE_GITHUB_TOKEN") {
        secrets.entry("GITHUB_TOKEN".into()).or_insert(token);
    }
    secrets.extend(assignment.project_secrets.clone());
    let redactions: Vec<_> = secrets
        .values()
        .filter(|value| !value.is_empty())
        .cloned()
        .collect();
    let mut expression = ExpressionContext::new(BTreeMap::new(), secrets, spec.variables.clone());
    let mut job_env = BTreeMap::new();
    for (key, value) in &spec.workflow_env {
        job_env.insert(key.clone(), evaluate_template(value, &expression));
    }
    expression.env = job_env.clone();
    for (key, value) in &spec.job_env {
        job_env.insert(key.clone(), evaluate_template(value, &expression));
    }
    job_env.insert("FORGE_RUN_ID".into(), assignment.run_id.clone());
    job_env.insert("FORGE_JOB_ID".into(), assignment.job_id.clone());
    job_env.insert("FORGE_REPOSITORY".into(), assignment.repository.clone());
    job_env.insert("FORGE_REF".into(), assignment.source_ref.clone());
    job_env.insert("FORGE_SHA".into(), assignment.commit_sha.clone());

    let steps = if spec.steps.is_empty() {
        vec![forge_protocol::WorkflowStep {
            name: assignment.name.clone(),
            run: Some(assignment.command.clone()),
            ..Default::default()
        }]
    } else {
        spec.steps
    };
    let mut exit_code = 0;
    for (index, step) in steps.into_iter().enumerate() {
        if send_step_report(&sender, assignment, index as u32, false, 0)
            .await
            .is_err()
        {
            exit_code = 1;
            break;
        }
        if let Some(action) = step.uses.as_deref() {
            let _ = send_log(
                &sender,
                &assignment.run_id,
                "stderr",
                &format!("unsupported action step: {action}"),
            )
            .await;
            exit_code = 1;
            let _ = send_step_report(&sender, assignment, index as u32, true, exit_code).await;
            break;
        }
        let Some(command_template) = step.run.as_deref() else {
            let _ = send_step_report(&sender, assignment, index as u32, true, 0).await;
            continue;
        };
        let mut step_env = job_env.clone();
        expression.env = step_env.clone();
        for (key, value) in &step.env {
            step_env.insert(key.clone(), evaluate_template(value, &expression));
        }
        expression.env = step_env.clone();
        let command = evaluate_template(command_template, &expression);
        let _ = send_log(
            &sender,
            &assignment.run_id,
            "stdout",
            &format!("Starting step: {}", step.name),
        )
        .await;
        if send_step_report(&sender, assignment, index as u32, true, exit_code)
            .await
            .is_err()
        {
            exit_code = 1;
            break;
        }
        exit_code = execute_shell_step(
            &command,
            &step_env,
            &workspace,
            &assignment.run_id,
            sender.clone(),
            &redactions,
            step.timeout_minutes,
        )
        .await;
        if exit_code != 0 {
            break;
        }
    }
    if let Err(error) = tokio::fs::remove_dir_all(&workspace).await {
        warn!(%error, "failed to remove job workspace");
    }
    exit_code
}

async fn send_step_report(
    sender: &mpsc::Sender<RunnerFrame>,
    assignment: &JobAssignment,
    step_index: u32,
    finished: bool,
    exit_code: i32,
) -> Result<(), mpsc::error::SendError<RunnerFrame>> {
    sender
        .send(RunnerFrame {
            payload: Some(runner_frame::Payload::Step(JobStepReport {
                job_id: assignment.job_id.clone(),
                idempotency_key: assignment.idempotency_key.clone(),
                step_index,
                finished,
                exit_code,
            })),
        })
        .await
}

async fn execute_shell_step(
    script: &str,
    env: &BTreeMap<String, String>,
    workspace: &std::path::Path,
    run_id: &str,
    sender: mpsc::Sender<RunnerFrame>,
    redactions: &[String],
    timeout_minutes: Option<u64>,
) -> i32 {
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(script)
        .current_dir(workspace)
        .env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    if let Some(home) = std::env::var_os("HOME") {
        command.env("HOME", home);
    }
    command
        .envs(env)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = send_log(&sender, run_id, "stderr", &error.to_string()).await;
            return 1;
        }
    };
    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");
    let out_task = tokio::spawn(forward_lines(
        BufReader::new(stdout),
        sender.clone(),
        run_id.to_owned(),
        "stdout",
        redactions.to_vec(),
    ));
    let err_task = tokio::spawn(forward_lines(
        BufReader::new(stderr),
        sender.clone(),
        run_id.to_owned(),
        "stderr",
        redactions.to_vec(),
    ));
    let status = if let Some(minutes) = timeout_minutes {
        let timeout = Duration::from_secs(minutes.clamp(1, 7 * 24 * 60).saturating_mul(60));
        match tokio::time::timeout(timeout, child.wait()).await {
            Ok(status) => status,
            Err(_) => {
                let _ = child.kill().await;
                let _ = send_log(&sender, run_id, "stderr", "step timed out").await;
                return 124;
            }
        }
    } else {
        child.wait().await
    };
    let _ = out_task.await;
    let _ = err_task.await;
    status.ok().and_then(|status| status.code()).unwrap_or(1)
}

async fn prepare_workspace(
    assignment: &JobAssignment,
    sender: &mpsc::Sender<RunnerFrame>,
) -> Result<PathBuf, ()> {
    let has_source = !assignment.repository.is_empty() || !assignment.commit_sha.is_empty();
    if has_source
        && (!valid_github_repository(&assignment.repository)
            || !valid_commit_sha(&assignment.commit_sha))
    {
        let _ = send_log(
            sender,
            &assignment.run_id,
            "stderr",
            "repository or commit is invalid for GitHub checkout",
        )
        .await;
        return Err(());
    }
    let safe_run = safe_path_component(&assignment.run_id);
    let safe_job = safe_path_component(&assignment.job_id);
    let workspace = std::env::temp_dir()
        .join("forge-workspaces")
        .join(safe_run)
        .join(&safe_job);
    if tokio::fs::try_exists(&workspace).await.unwrap_or(false) {
        tokio::fs::remove_dir_all(&workspace)
            .await
            .map_err(|error| {
                warn!(%error, "could not remove stale job workspace");
            })?;
    }
    tokio::fs::create_dir_all(workspace.parent().expect("workspace parent"))
        .await
        .map_err(|error| warn!(%error, "could not create job workspace parent"))?;
    if !has_source {
        tokio::fs::create_dir_all(&workspace)
            .await
            .map_err(|error| {
                warn!(%error, "could not create job workspace");
            })?;
        return Ok(workspace);
    }
    let token = std::env::var("FORGE_GITHUB_TOKEN")
        .ok()
        .filter(|token| !token.is_empty());
    let askpass = if token.is_some() {
        let path = workspace
            .parent()
            .expect("workspace parent")
            .join(format!("askpass-{}", safe_job));
        tokio::fs::write(&path, "#!/bin/sh\ncase \"$1\" in\n  *Username*) printf '%s\\n' x-access-token ;;\n  *) printf '%s\\n' \"$FORGE_GIT_PASSWORD\" ;;\nesac\n")
            .await
            .map_err(|error| warn!(%error, "could not create git askpass helper"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
                .map_err(|error| warn!(%error, "could not secure git askpass helper"))?;
        }
        Some(path)
    } else {
        None
    };
    let repository_url = format!("https://github.com/{}.git", assignment.repository);
    let mut clone_command = Command::new("git");
    clone_command
        .args(["clone", "--no-checkout", &repository_url])
        .arg(&workspace);
    configure_git_auth(&mut clone_command, askpass.as_deref(), token.as_deref());
    let clone = clone_command
        .output()
        .await
        .map_err(|error| warn!(%error, "could not start git clone"))?;
    if !clone.status.success() {
        let message = String::from_utf8_lossy(&clone.stderr);
        let _ = send_log(
            sender,
            &assignment.run_id,
            "stderr",
            &format!("git clone failed: {}", message.trim()),
        )
        .await;
        let _ = tokio::fs::remove_dir_all(&workspace).await;
        if let Some(path) = &askpass {
            let _ = tokio::fs::remove_file(path).await;
        }
        return Err(());
    }
    let workspace_string = workspace.to_string_lossy().into_owned();
    let mut fetch_command = Command::new("git");
    fetch_command.args([
        "-C",
        &workspace_string,
        "fetch",
        "origin",
        &assignment.commit_sha,
    ]);
    configure_git_auth(&mut fetch_command, askpass.as_deref(), token.as_deref());
    let fetch = fetch_command
        .output()
        .await
        .map_err(|error| warn!(%error, "could not start git fetch"))?;
    if !fetch.status.success() {
        let message = String::from_utf8_lossy(&fetch.stderr);
        let _ = send_log(
            sender,
            &assignment.run_id,
            "stderr",
            &format!("git fetch failed: {}", message.trim()),
        )
        .await;
        let _ = tokio::fs::remove_dir_all(&workspace).await;
        if let Some(path) = &askpass {
            let _ = tokio::fs::remove_file(path).await;
        }
        return Err(());
    }
    if let Some(path) = &askpass {
        let _ = tokio::fs::remove_file(path).await;
    }
    let checkout = Command::new("git")
        .args([
            "-C",
            &workspace_string,
            "checkout",
            "--detach",
            &assignment.commit_sha,
        ])
        .output()
        .await
        .map_err(|error| {
            warn!(%error, "could not start git checkout");
        })?;
    if !checkout.status.success() {
        let message = String::from_utf8_lossy(&checkout.stderr);
        let _ = send_log(
            sender,
            &assignment.run_id,
            "stderr",
            &format!("git checkout failed: {}", message.trim()),
        )
        .await;
        let _ = tokio::fs::remove_dir_all(&workspace).await;
        return Err(());
    }
    Ok(workspace)
}

fn safe_path_component(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn valid_github_repository(repository: &str) -> bool {
    let mut parts = repository.split('/');
    let valid_part = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    };
    matches!((parts.next(), parts.next(), parts.next()), (Some(owner), Some(name), None) if valid_part(owner) && valid_part(name))
}

fn valid_commit_sha(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

async fn forward_lines<R: tokio::io::AsyncRead + Unpin>(
    reader: BufReader<R>,
    sender: mpsc::Sender<RunnerFrame>,
    run_id: String,
    stream: &'static str,
    redactions: Vec<String>,
) -> io::Result<()> {
    let mut lines = reader.lines();
    while let Some(line) = lines.next_line().await? {
        let mut line = line;
        for secret in &redactions {
            line = line.replace(secret, "[REDACTED]");
        }
        let line = if line.len() > 16_384 {
            line.chars().take(16_384).collect()
        } else {
            line
        };
        send_log(&sender, &run_id, stream, &line)
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "runner stream closed"))?;
    }
    Ok(())
}

fn configure_git_auth(
    command: &mut Command,
    askpass: Option<&std::path::Path>,
    token: Option<&str>,
) {
    command.env_clear().env("GIT_TERMINAL_PROMPT", "0");
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    if let Some(home) = std::env::var_os("HOME") {
        command.env("HOME", home);
    }
    command.env("GIT_CONFIG_NOSYSTEM", "1");
    if let (Some(askpass), Some(token)) = (askpass, token) {
        command
            .env("GIT_ASKPASS", askpass)
            .env("FORGE_GIT_PASSWORD", token);
    }
}

async fn send_log(
    sender: &mpsc::Sender<RunnerFrame>,
    run_id: &str,
    stream: &str,
    line: &str,
) -> Result<(), mpsc::error::SendError<RunnerFrame>> {
    sender
        .send(RunnerFrame {
            payload: Some(runner_frame::Payload::Log(forge_protocol::v1::RunLogLine {
                run_id: run_id.into(),
                stream: stream.into(),
                line: line.into(),
            })),
        })
        .await
}

fn registration_frame(runner_id: &str) -> RunnerFrame {
    RunnerFrame {
        payload: Some(runner_frame::Payload::Registration(RunnerRegistration {
            runner_id: runner_id.into(),
            name: runner_id.into(),
            platform: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
            labels: vec!["self-hosted".into()],
            executors: vec!["native".into()],
            cpu: 1,
            memory_mb: 1024,
            max_concurrent_jobs: 1,
            supports_project_secrets: true,
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn source_free_job_uses_a_disposable_workspace() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let assignment = JobAssignment {
            run_id: format!("workspace-test-{unique}"),
            job_id: "job".into(),
            ..Default::default()
        };
        let (sender, _receiver) = mpsc::channel(4);
        let workspace = prepare_workspace(&assignment, &sender).await.unwrap();
        assert_ne!(workspace, std::env::current_dir().unwrap());
        assert!(workspace.is_dir());
        tokio::fs::remove_dir_all(workspace.parent().unwrap())
            .await
            .unwrap();
    }
}
