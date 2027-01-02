# AGENTS.md

## Layout

- `server/` — Rust backend (Axum + SQLx). Single crate; modules live in `server/src/` under `application/`, `infrastructure/`, `models/`, `operations/`, and `routes/`. PostgreSQL repositories live in `infrastructure/postgres/` and Apalis setup/worker in `infrastructure/apalis.rs`.
- `web/` — Vue 3 + Vite scaffold only; dashboard functionality is not implemented yet.
- `docs/validation.md` — verified Apalis findings. Read before integrating job scheduling.

## Dev setup and commands

Tool versions live in `server/mise.toml` (Rust) and `web/mise.toml` (Node). Root `mise.toml` only defines monorepo roots.

```sh
# Start / reset dev PostgreSQL and Memcached (Podman Compose, credentials dawnplane/dawnplane)
cd server
mise run dev:environment
mise run dev:environment:rm

# Run server (debug builds load server/.env.development, then server/.env relative to cwd)
cd server
cp .env.example .env.development
cargo run

# Checks
cd server
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

- `#[sqlx::test]` creates temporary databases, so tests need a reachable `DATABASE_URL` whose role can create databases. Start the dev Postgres first, then:
    - Full suite: `cd server && DATABASE_URL=postgres://dawnplane:dawnplane@127.0.0.1:5432/dawnplane cargo test`
    - Focused integration test: `cargo test --test schema <test_name>`
    - DB-free config test: `cargo test --lib`
- SQLx queries are runtime (`sqlx::query`), not compile-time macros; builds do not need `DATABASE_URL`. `server/.cargo/config.toml` forces `SQLX_OFFLINE` so `apalis-postgres` uses its bundled query cache.
- Formatting: Rust uses `cargo fmt`. Prettier (`.prettierrc`, tabWidth 4) covers Markdown/JSON/YAML/TS/Vue/HTML/CSS; TOML uses Taplo. VS Code mappings are in `.vscode/settings.json`.
- Web checks: `cd web && npm test && npm run build` (Vitest + production build; uses npm/package-lock, not Bun). Use `npm run test:watch` for interactive testing.

## Server conventions

- There is one reversible, combined migration: `server/migrations/0001_foundation.up.sql` / `.down.sql`, embedded and run on startup. If you change it after using the local dev DB, reset the container/volume with `mise run dev:environment:rm`.
- Prefix all table, index, and trigger names with `dawnplane_`. The `set_updated_at()` function is the exception (unprefixed).
- IDs are generated in Rust with `Uuid::new_v4()`; UUID primary keys have no DB defaults.
- Enum integer values and field validation live in `server/src/models/`; enum-like DB columns are plain `INTEGER` with no `CHECK` constraints or enum defaults. Keep server enums aligned with persisted integers. DB keeps structural constraints (keys, FKs, cascades, unique indexes).
- Keep the core schema runtime-agnostic: `dawnplane_agent_runtimes.kind` is free text and runtime-specific settings belong in that row's JSONB `config`, not runtime-specific columns. Agents reference a runtime in the same organization via `agent_runtime_id` and keep only agent-specific settings in `dawnplane_agents.config`.
- Persist the one-active-run-per-session guard via the partial unique index on `dawnplane_agent_runs`; Apalis is only the scheduler.
- `ApplicationConfiguration` (`server/src/application/configuration.rs`) reads `DATABASE_URL` (required), `MEMCACHED_URL` (required, `memcache://` scheme), `AUTHENTICATION_JWT_SECRET` (required, at least 32 bytes), `BIND_ADDR`, `UPSTREAM_BASE_URLS` (comma-separated Dawnplane public-facing URLs), and `RUST_LOG`. OpenCode server URLs come from each agent runtime's `config.base_url` and are not validated against `UPSTREAM_BASE_URLS`; each agent's `config.agent` selects the OpenCode agent name.
- Authentication uses HS256 JWT access tokens tied to a PostgreSQL refresh-token session, with rotating refresh tokens stored only as SHA-256 digests. Passwords are Argon2id hashes in `dawnplane_user_credentials`. Creating an organization requires authentication and adds the creator as its `admin`. PostgreSQL remains the source of truth; Memcached caches session user info and organization roles with TTLs, invalidated on logout/refresh/revocation. Memcached is also required for fixed-window API rate limiting (`routes/rate_limit.rs`); runtime cache failures fail requests with a service-unavailable response instead of falling back to PostgreSQL or allowing the request.
- Internal `Permission` values (`models/authorization.rs`) map to `OrganizationRole` and are enforced on organization-scoped routes via `AuthorizationService`; permissions are not exposed over HTTP. Organization list endpoints scope results to the caller's memberships.
- Agent invocation queues an Apalis PostgreSQL job in the same transaction as `dawnplane_agent_runs` (`operations/runs.rs`); the worker in `infrastructure/apalis.rs` executes it. Apalis owns its schema and retries; `dawnplane_agent_runs` tracks execution state. Tests use an in-process Axum stub for the OpenCode HTTP API.
- Keep functions free of unnecessary blank lines; comment only non-obvious constraints/invariants.

## Runtime integration facts

- OpenCode V2 integration uses its HTTP API; the adapter lives in `agent_runtimes/opencode.rs`. A prompt is only queued until the session settles, output is read from session messages, and the upstream event stream is not durable. OpenCode `agent` is configured per Dawnplane agent; invocations target a task, resolving location from the task or its project, and sessions are scoped by task, agent, and location.
- Apalis recovery is at-least-once; handlers must be idempotent.
