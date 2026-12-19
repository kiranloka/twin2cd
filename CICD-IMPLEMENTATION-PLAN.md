# Forge CI/CD Implementation Plan

## Goal

Make Forge a general CI/CD platform that can receive source-control events, run a workflow for the exact source revision, schedule dependent jobs on suitable runners, stream logs and status to the dashboard, and deploy through user-defined workflow steps.

Amazon ECR and EC2 are one deployment target. The controller and workflow engine must remain provider-neutral; AWS-specific behavior belongs in workflow commands, credentials, runner configuration, or optional actions.

## Target end-to-end flow

1. A user creates a project and associates it with a source repository.
2. The user creates, validates, and saves a workflow for the project.
3. A GitHub push, pull request, schedule, or manual request creates a run with the event, branch/ref, commit SHA, repository, and actor recorded.
4. Forge selects workflows whose triggers and branch rules match the event.
5. The scheduler makes only dependency-ready jobs available to compatible runners.
6. A runner leases a job, checks out the requested revision into an isolated workspace, receives the authorized job environment, and executes its steps.
7. The runner streams logs, renews its lease, and reports completion. Forge updates job and run states and schedules newly-ready dependents.
8. The dashboard shows deliveries, runs, jobs, logs, errors, and deployment results. Users can cancel runs and inspect the checked-out revision.

For an EC2/ECR deployment, the workflow itself performs the generic steps: authenticate to ECR, build and tag an image, push it, and run the deployment command. Forge should not assume a single image registry, cloud provider, or deployment mechanism.

## Current implementation snapshot

### Present in the repository

- Authenticated project, workflow, run, runner, secret, and webhook API routes.
- Workflow YAML parser, validator, dependency graph compiler, and an in-process native/container run engine.
- GitHub webhook signature validation, delivery deduplication, delivery storage, and push-job creation.
- Runner registration with scoped tokens, outbound gRPC stream, heartbeat, job leases, completion reports, and expired-lease recovery.
- Runner log forwarding and a dashboard log poller.
- Local development startup through `pnpm dev`; SQLite and a development API token are defaults.

### Known gaps

- Dashboard actions for project creation, workflow save/run, GitHub setup, and runner registration are placeholders. Some pages still show mock data.
- Webhooks currently execute only GitHub push triggers synchronously; pull requests and schedules, async processing, delivery replay, and detailed failure diagnostics remain to be implemented.
- Workflow and job dependencies are persisted and gated, but runner requirements/labels are not used for assignment and dependency/state behavior has not had end-to-end lifecycle coverage.
- Runner checkout supports public repositories and private GitHub repositories through one runner-wide `FORGE_GITHUB_TOKEN`. Project-scoped credential selection and private checkout on a runner pool are not implemented.
- Workflow step/environment templates execute on runners, but Forge-managed secrets remain process-memory only and are not delivered to runners. gRPC is plaintext, so runner traffic must stay on a trusted private network.
- Per-job workspaces are cleaned after normal completion, but not reliably after runner process crashes; manual jobs without a source revision still use the runner process working directory.
- Runner capability matching and full declared concurrency are not fully enforced.
- The action, artifact, cache, and deployment surfaces are incomplete; the remote executor is not implemented.
- Production API-token administration, full tenant isolation enforcement, PostgreSQL wiring, OTEL export, signed releases, and production deployment setup remain unfinished.
- No complete project specification document was found in the repository; this plan records the project goal and the milestone scope already identified.

## Work plan

### Implementation progress

- **Implemented in the current passes:** additive run provenance fields (repository, ref, commit SHA, actor); push trigger branch matching (`*` and `?`); suppression of deleted/non-branch pushes; ambiguous repository-to-project mapping fails closed; webhook delivery and matching run/job graph remain transactional and idempotent; `needs` dependencies are persisted for webhook and manual runs; the scheduler leases only dependency-ready jobs and recursively skips failed descendants or marks descendants unknown after lease recovery; repository/ref/SHA are sent to runners; public and private GitHub checkout works when the runner has a read-only `FORGE_GITHUB_TOKEN`; workflow/job/step environment templates and variables are persisted without resolved secrets; runners execute separate steps, resolve expressions against runner-local `FORGE_SECRET_*`, honor step timeouts, and redact known secret values from logs.
- **Still needed before calling that flow production-ready:** durable project/environment-scoped Forge secret storage and authenticated delivery; TLS for gRPC; scoped private repository credentials per project; workspace cleanup after runner process crashes; runner capability matching; dedicated trigger/delivery fields and richer webhook diagnostics; action execution; and end-to-end lifecycle coverage. See [RUNNER-SETUP.md](RUNNER-SETUP.md) for current runner configuration and its trust-boundary limits.

### Phase 0 — Stabilize and document the current baseline

- [ ] Maintain the SQLx `Any` compatibility fixes for nullable columns used by SQLite and PostgreSQL.
- [ ] Reconcile `Cargo.lock` and Bollard's HTTP/pipe feature configuration for supported platforms.
- [ ] Add a clear local setup guide describing dashboard, API, database, runner, and development-token startup.
- [ ] Label UI areas that are still read-only or unavailable; remove fake success/status indicators and mock values from operational views.
- [ ] Establish workspace-level CI checks for formatting, type checks, builds, unit tests, and lifecycle tests.

**Done when:** a clean checkout can start the API and dashboard, pass authenticated health checks, and expose an accurate description of what is functional.

### Phase 1 — Define the workflow and run contract

- [ ] Specify the supported workflow schema: event triggers, branch/ref filters, jobs, `needs`, conditions, runner requirements, environment, secrets, timeouts, and step behavior.
- [ ] Add an immutable run context containing repository identity, event/delivery ID, ref, branch, commit SHA, actor, and trigger type.
- [ ] Validate unsupported or unsafe fields at save/compile time and return useful file/field errors.
- [ ] Define job/step states and state transitions for queued, ready, leased, running, successful, failed, skipped, cancelled, timed out, and recovered jobs.
- [ ] Define idempotency rules for duplicate webhooks, retried jobs, runner reconnects, and completion reports.
- [ ] Version the workflow and runner protocol contracts.

**Done when:** validation and API documentation describe exactly what a workflow means and every run can be traced to one immutable source revision and event.

### Phase 2 — Correct webhook-to-scheduler behavior

- [ ] Parse and persist GitHub event fields needed by runs, especially repository full name, `ref`, commit SHA, and delivery ID.
- [ ] Match a repository to exactly one authorized project; reject or explicitly handle ambiguous matches.
- [ ] Apply workflow event and branch/ref filters before creating runs.
- [ ] Create one run and its complete job graph transactionally, preserving `needs` and job-level runner requirements.
- [ ] Schedule only root jobs initially. Schedule dependents only after all dependencies succeed; skip descendants after failures according to the documented policy.
- [ ] Ensure multiple runners cannot lease a dependent job prematurely.
- [ ] Keep webhook handling fast: verify signature, persist delivery/event, enqueue work, return an accepted response, and process asynchronously.
- [ ] Add delivery inspection, replay/redelivery policy, failure reason, and duplicate status to the API.
- [ ] Verify webhook signatures with constant-time comparison and avoid logging secrets or full sensitive payloads.

**Done when:** a push to a non-matching branch creates no run; a matching push creates one idempotent run for the exact commit; job dependencies are respected under concurrent runners.

### Phase 3 — Make runner execution suitable for arbitrary repositories

- [ ] Give each job an isolated workspace and clean it up after completion, cancellation, timeout, or runner recovery.
- [ ] Implement repository checkout for the exact commit SHA using the configured repository credentials; support public repositories and secure private-repository credentials.
- [ ] Pass a documented event/job context to steps, including repository, ref, commit SHA, run ID, job ID, and workspace path.
- [ ] Execute steps as individual lifecycle units rather than flattening all steps into one opaque command. Persist step start/end, exit status, output, and error.
- [ ] Inject only authorized project/environment secrets into the job process, redact secret values from logs, and never return secrets to dashboard APIs.
- [ ] Enforce runner labels, executor requirements, platform, capacity, and maximum concurrent jobs when matching assignments.
- [ ] Implement orderly process-tree cancellation and executor cleanup; verify containers are removed on cancellation and startup failures.
- [ ] Define retry and lease-expiry semantics so a recovered job cannot deploy twice unexpectedly.
- [ ] Either implement the remote executor or reject it clearly until supported.

**Done when:** a runner can execute a multi-step workflow against the exact checked-out commit, with correct env/secrets, logs, cancellation, and retry behavior.

### Phase 4 — Complete the setup and operations UI

- [ ] Make project create, edit, repository validation, and project detail actions functional.
- [ ] Add project-scoped workflow selection, editing, validation, save/version history, manual run, and run-to-project association.
- [ ] Build a GitHub webhook setup view with the actual endpoint, event types, secret configuration status, test-delivery result, recent deliveries, and actionable errors.
- [ ] Make runner registration functional and show the one-time token safely; provide copyable runner service configuration and online/offline status.
- [ ] Replace mock secret data with authenticated secret CRUD and project/environment scoping.
- [ ] Replace mock git-checkout settings, actions, artifacts, and deployments with API-backed views or label them as unavailable until implemented.
- [ ] Make run details show run context, commit link, per-job dependency/status, per-step status, logs, cancellation, and retry actions.
- [ ] Add pagination and stable cursors for runs, jobs, deliveries, and logs.
- [ ] Show real backend health; distinguish missing configuration, authentication failure, API failure, and an empty result.

**Done when:** a user can onboard a project, save a workflow, register a runner, configure a webhook, trigger a run, and diagnose the result entirely from the dashboard.

### Phase 5 — Generic CI capabilities

- [ ] Implement the supported trigger set: push, pull request, manual, and schedule, with explicit filters and documented semantics.
- [ ] Add workflow/job conditions and step outputs where required by the workflow contract.
- [ ] Define reusable actions/plugins with version pinning, input validation, permission boundaries, and failure semantics.
- [ ] Add artifact upload/download with retention and per-run authorization.
- [ ] Add cache keys, restore/save behavior, size limits, and tenant isolation.
- [ ] Add matrix expansion only after scheduler load limits and cancellation semantics are defined.
- [ ] Define workflow concurrency groups and cancellation of superseded runs.

**Done when:** common build/test/release pipelines can be represented without Forge-specific code for a particular cloud provider.

### Phase 6 — Deployment and operations integrations

- [ ] Support deployment environments, approvals, environment-scoped secrets, deployment history, and rollback hooks.
- [ ] Keep deploy behavior composable from generic workflow steps/actions. ECR/EC2 can be documented as one example integration.
- [ ] Provide a supported method to publish build metadata and immutable image/artifact references between jobs.
- [ ] Document safe deploy patterns such as immutable image tags, health checks, and rollback rather than relying on mutable `latest` tags.
- [ ] For an EC2/ECR runner, use an EC2 instance role with only the required ECR permissions; avoid long-lived AWS keys in workflow YAML. Authenticate Docker with `aws ecr get-login-password`.

**Done when:** a workflow can build, publish, deploy, verify health, and report deployment state without hard-coded cloud assumptions in Forge's scheduler.

### Phase 7 — Production hosting at `twin2cd.reviate0.com`

- [ ] Point DNS for `twin2cd.reviate0.com` to the EC2 public endpoint or load balancer.
- [ ] Terminate HTTPS at a reverse proxy/load balancer and renew certificates automatically.
- [ ] Route `/` to the Next.js production server. Route `/hooks/github` to the Forge HTTP API on port 8080. Keep the API URL used by Next.js internal (for example `http://127.0.0.1:8080`) when services share a host.
- [ ] Keep gRPC port 8081 private to registered runners; do not expose SQLite files or database ports publicly.
- [ ] Run API, dashboard, and runner as supervised production services (for example systemd), with non-root users, restart policies, health checks, bounded logs, and graceful shutdown.
- [ ] Configure production database, migrations, backup/restore, secret storage, and retention before relying on runs or delivery history.
- [ ] Set `FORGE_GITHUB_WEBHOOK_SECRET` to a high-entropy secret and `FORGE_GITHUB_ORGANIZATION_ID` to the intended organization. Configure the same webhook secret in GitHub.
- [ ] Use a production API-token bootstrap/rotation process; disable development-token behavior.
- [ ] Add monitoring and alerts for API health, runner connectivity, queue age, lease recovery, failed webhooks, disk/workspace use, and deployment failures.

GitHub webhook URL for the hosted service:

```text
https://twin2cd.reviate0.com/hooks/github
```

Configure GitHub to send JSON push events and store the shared secret securely. A local-only URL such as `localhost` is not reachable by GitHub.

**Done when:** the hostname serves the production dashboard over HTTPS, GitHub can deliver a signed webhook, the private runner can connect, and service/database restarts do not lose required state.

### Phase 8 — Milestone 7 and broader production hardening

- [ ] Complete live PostgreSQL pool/migration wiring behind `--features postgres` and verify the same repository behavior on SQLite and PostgreSQL.
- [ ] Enforce tenant boundaries in every read, write, webhook mapping, runner operation, secret access, and log query; add cross-tenant authorization coverage.
- [ ] Complete OTEL traces/metrics/log export, including request IDs and run/job correlation, with secret-safe attributes.
- [ ] Produce signed release artifacts and verify signatures in install/update flows.
- [ ] Define upgrade/migration compatibility and recovery procedures.

**Done when:** PostgreSQL deployment, tenant-isolation checks, telemetry, and signed release verification are part of the supported production process.

## First production acceptance scenario

Use one test repository before onboarding all four projects:

1. Create a project whose repository value exactly matches GitHub's `owner/repo` full name.
2. Save a one-job workflow that checks out the event commit, builds/tests, and publishes an immutable artifact or image tag.
3. Configure a push webhook at `https://twin2cd.reviate0.com/hooks/github` with a high-entropy secret.
4. Register a runner with only the labels and permissions this workflow needs.
5. Push a commit to a configured branch and verify the delivery ID, commit SHA, run/job graph, checked-out SHA, live logs, exit code, and resulting image/artifact digest in Forge.
6. Push to a branch that does not match and verify that no run is queued.
7. Force a test failure and verify dependent deploy jobs are skipped and the deployed service remains unchanged.
8. Restart the API and runner during a test job and verify lease recovery is visible and does not cause an unintended duplicate deployment.

Do not enable production deployment webhooks until branch/ref filtering, exact-commit checkout, dependency scheduling, secret handling, and runner authorization all pass this scenario.
