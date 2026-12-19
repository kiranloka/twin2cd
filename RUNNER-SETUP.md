# Forge runner setup

The runner connects outbound to Forge over gRPC. Configure TLS on the controller and keep the runner port reachable only from trusted runner hosts.

For a hosted controller, set `FORGE_ENV=production`, `FORGE_GRPC_TLS_CERT` and `FORGE_GRPC_TLS_KEY` to PEM certificate and private-key file paths. The certificate must match the hostname used in the runner URL. Set `FORGE_SECRET_KEY` to a securely generated 32-byte key encoded as 64 hexadecimal characters. Back up this key separately from the database because existing encrypted secrets require it. Keep the key and TLS private key restricted to the controller service account.

## Runner environment

Configure the runner as a dedicated, non-root service. Store its environment file with owner-only permissions (for example, `/etc/forge/runner.env`, mode `0600`) and load it from the service manager:

```text
FORGE_RUNNER_ID=runner-prod-1
FORGE_RUNNER_TOKEN=<token shown when registering this runner>
FORGE_CONTROLLER_GRPC_URL=https://runner.example.internal:8081
FORGE_GRPC_CA_CERT=<optional PEM CA certificate path>
FORGE_GITHUB_TOKEN=<read-only fine-grained GitHub token>
FORGE_SECRET_NPM_TOKEN=<optional workflow secret>
```

Use a GitHub token with read-only Contents access and access only to the repositories this runner needs. `FORGE_GITHUB_TOKEN` is used through a temporary Git askpass helper for private clone/fetch operations and is also available to workflows as `${{ secrets.GITHUB_TOKEN }}`. The token is not written to the workflow database, command line, or Git remote URL. Use a certificate trusted by the runner, or provide a private CA through `FORGE_GRPC_CA_CERT`.

The public dashboard and GitHub webhook are hosted at `https://twin2cd.reviate0.com` and `https://twin2cd.reviate0.com/hooks/github`. The runner gRPC endpoint is configured separately. Project secrets are sent only over TLS to runners that support them. Local development permits plaintext loopback. A remote plaintext runner requires the explicit `FORGE_RUNNER_ALLOW_INSECURE=1` setting and cannot receive project secrets.

Additional runner-local workflow secrets use the `FORGE_SECRET_<NAME>` form and are available as `${{ secrets.NAME }}`. Secret values are redacted from runner log lines when the complete value appears. Do not put secrets directly in workflow YAML or commands.

## Workflow execution

The queued runner path evaluates workflow-level `environment`, job `env`, and step `env` in that order. `variables` and `secrets` expressions are resolved by the runner. Each `run` step starts as a separate shell process, stops the job on a non-zero exit, and honors its step timeout. `uses` action steps currently fail clearly as unsupported.

Example:

```yaml
version: "1"
name: Build
triggers:
  - type: git_push
    branches: [main]
environment:
  IMAGE_TAG: "${{ variables.RELEASE_TAG }}"
jobs:
  build:
    name: Build image
    env:
      REGISTRY_TOKEN: "${{ secrets.GITHUB_TOKEN }}"
    steps:
      - name: Build
        run: docker build -t "$IMAGE_TAG" .
      - name: Publish
        run: ./scripts/publish-image.sh "$IMAGE_TAG"
```

Forge's current `/api/v1/secrets` values remain in API-process memory and are not delivered to remote runners. Use runner-local `FORGE_SECRET_*` variables until durable, project-scoped secret storage and authenticated secret delivery are implemented. A single runner token is available to every job assigned to that runner, so dedicate runners to trust boundaries and avoid sharing a runner across projects with different secret access.
