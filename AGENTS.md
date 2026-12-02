# AGENTS.md — Production Rust Backend Guidelines

## 1. Workflow & Incremental Delivery

- **Plan before coding**: For non-trivial features, schema changes, or architectural refactors, outline a concise step-by-step plan and confirm key trade-offs before editing files.
- **Small, compilable steps**: Deliver one focused milestone at a time. Keep each change minimal, compilable, and verifiable rather than attempting a big-bang rewrite.
- **No scope creep**: Do not refactor unrelated modules, introduce speculative abstractions, or pre-build future phases unless explicitly requested.
- **Clarity before optimization**: Prioritize correctness, readability, and clean data flow first. Only introduce micro-optimizations, `unsafe`, parallelism, or SIMD when profiling or requirements justify it (while avoiding obvious algorithmic pitfalls like accidental O(n^2)).
- **Explain non-obvious trade-offs**: Briefly explain *why* when introducing complex Rust patterns (lifetimes, `Pin`, interior mutability, trait objects vs. generics, or lock choices).

## 2. Architecture & Layer Boundaries

- **Strict separation of concerns**: Keep HTTP transport (`api`), business orchestration (`service`), pure domain models/rules (`domain`), and persistence/external I/O (`storage`/`infra`) decoupled.
- **Dependency direction**: `api` -> `service` -> `domain` <- `storage`/`infra`. Pure `domain` crates/modules must never depend on web (`axum`) or database (`sqlx`) frameworks.
- **Thin HTTP handlers**: Handlers only extract/validate input, invoke the service layer, and map `AppError` to HTTP responses. Never write raw SQL or core business logic inside handlers.
- **Explicit dependency injection**: Share state and clients via Axum `State` (`Arc<AppState>`). Never introduce global mutable singletons (`lazy_static`/`OnceLock` wrapping mutable state).

## 3. Error Handling & Safety

- **No `.unwrap()` in production paths**: Propagate fallible operations with `?`. Use `.expect("clear invariant reason")` only for provable invariants. `.unwrap()` is acceptable in unit tests.
- **Error crates**: Use `thiserror` for structured domain/library errors and `anyhow` (with `.context(...)`) at binary/CLI entrypoints.
- **Never swallow errors**: Do not silently discard `Result` values in cleanup, rollback, background tasks, or persistence paths; handle or log them explicitly.
- **Avoid `unsafe`**: Do not write `unsafe` unless strictly necessary. If unavoidable, isolate it in a minimal wrapper with a `// SAFETY:` comment documenting all invariants.

## 4. Idiomatic Rust & Performance Hygiene

- **Pragmatic borrowing**: Prefer borrowing (`&T`, `&str`, `&[T]`) over unnecessary allocations, and use `Cow<'_, str>` when ownership is conditional. Do not contort APIs with complex lifetimes when a cheap `.clone()` or `Arc` on a non-hot path keeps the code significantly simpler.
- **Make invalid states unrepresentable**: Use enums and newtypes for domain invariants. Prefer exhaustive `match` over catch-all `_` on internal enums so compiler checks catch new variants.
- **Clean functions**: Keep functions focused, use early returns to flatten nesting, and group >4–5 parameters into a typed request/config struct.
- **Lean dependencies**: Define shared crate versions in root `[workspace.dependencies]` and inherit with `workspace = true`. Before adding a new crate, verify whether `std` or an existing workspace crate suffices, and briefly justify any addition.

## 5. Async, Concurrency & Lifecycle (Tokio)

- **Never block the executor**: Offload CPU-intensive work or blocking I/O to `tokio::task::spawn_blocking` (or `rayon` for CPU-bound data parallelism).
- **No std locks across `.await`**: Never hold a `std::sync::Mutex` or `RwLock` guard across an `.await` point. Prefer message passing (`tokio::sync::mpsc`) or narrow synchronous critical sections.
- **Backpressure & timeouts**: Prefer bounded channels over unbounded ones. Set explicit timeouts on all outbound network, RPC, and database calls.
- **Cancellation safety**: Account for dropped futures in `tokio::select!` and timed-out requests; ensure partial state updates cannot corrupt invariants.
- **Graceful shutdown**: Handle `SIGTERM`/`SIGINT` via a `CancellationToken` or shutdown signal—stop accepting new work, drain in-flight tasks, and flush buffered writes before exiting.
- **Structured logging**: Use `tracing` (`info!`, `warn!`, `error!`, `debug!`) with structured fields instead of `println!` / `dbg!`. Never log passwords, tokens, API keys, or PII.

## 6. Database & Migrations (PostgreSQL / SQLx)

- **Immutable migrations**: Never modify an already-applied migration file; always create a new forward migration.
- **Parameterized queries only**: Never interpolate user input into SQL strings.
- **No external I/O inside transactions**: Never hold an open DB transaction or pooled connection while making external HTTP/RPC calls.
- **Batching & pagination**: Batch high-frequency writes (e.g., `UNNEST` / bulk insert) instead of looping single-row inserts. Prefer keyset (cursor) pagination over deep `OFFSET` on large tables.
- **Offline query metadata**: If SQLx compile-time macros are enabled, update offline metadata (`cargo sqlx prepare --workspace`) whenever schemas or checked queries change.

## 7. HTTP API Contracts & Security

- **Unified error envelope**: Map all errors at the HTTP boundary through a central `AppError` into a consistent JSON shape (`code`, `message`, `request_id`). Never leak raw SQL errors, internal paths, or stack traces to clients.
- **Server-side enforcement**: Enforce authentication, authorization, input validation, rate limits, and request body size limits in middleware or extractors.
- **Secrets management**: Load secrets strictly from environment variables (`.env` for local dev only, never committed). Wrap sensitive values with `secrecy` when appropriate.

## 8. Comments, Docs & Testing

- **Explain *why*, not *what***: Avoid tautological comments that restate code. Document invariants, protocol quirks, SQL indexing assumptions, and non-obvious concurrency decisions.
- **Concise doc comments**: Add brief `///` docs on public APIs describing behavior and error conditions; avoid verbose boilerplate unless requested.
- **Targeted, deterministic tests**: Write unit tests (`#[cfg(test)]`) for domain rules, parsers, state transitions, and edge cases. Isolate tests from live external networks; gate integration tests that require PostgreSQL behind a feature or `#[ignore]` with clear setup instructions.

## 9. Agent Tooling & Verification Gates

- **Context hygiene**: **NEVER** read `Cargo.lock`, `target/`, or generated build artifacts unless explicitly debugging a build/lockfile issue.
- **Incremental verification**:
  1. Fast loop during edits: `cargo check --workspace --all-targets`
  2. Scoped tests: `cargo test -p <crate>`
  3. Before finalizing a task:
    - `cargo test --workspace`
    - `cargo clippy --workspace --all-targets --all-features -- -D warnings`
    - `cargo fmt --all -- --check`
- **Clean handoff**: Remove debug prints, commented-out code, and unused imports before finishing.

## 10. Project Map & Stack (Customize Per Repo)

- **Workspace Layout**:
  - `crates/domain` — Pure models, error types, and business rules (no I/O)
  - `crates/storage` — PostgreSQL/SQLx repositories, migrations, query logic
  - `crates/service` — Use-case orchestration and background workers
  - `bins/server` — Axum HTTP API entrypoint, middleware, and config loading
- **Core Stack**: `tokio`, `axum`, `tower-http`, `sqlx` (PostgreSQL), `reqwest` (`rustls`), `serde`, `thiserror`, `anyhow`, `tracing`