## Local instructions

Read `../pontia-docs/AGENTS.local.md` if it exists and treat it as part of this file's project instructions.

## Rules

- Delete unused code and replaced implementations in the same change; no fallbacks or compatibility layers. If a change breaks a released external contract (CLI, config, DB schema, APIs), ask the user whether to keep compatibility.
- When a new basic UI primitive is needed, first check the shadcn-svelte component catalog and add the component through the shadcn-svelte CLI instead of hand-rolling it.
- Do not modify any README file unless the user explicitly requests it.
- Do not restrict agent client release versions.
- For version bumps, update `VERSION` and `CHANGELOG.md` directly on `main`, commit the changes, and push `main` to `origin` without creating or pushing a Git tag. Run only version sync and automated checks and tests. Skip Docker E2E.
- When performing a pure file split of Rust code without changing behavior, refer to [Rust Module Refactoring](docs/agents/rust-module-refactoring.md) and [Rust Test Refactoring](docs/agents/rust-test-refactoring.md).

## Session security model

- `PONTIA_SESSION_TOKEN` is only a guardrail against accidental misuse. It is not a secret. Do not rely on it for authentication, authorization, or isolation between processes running under the same UID.
- The `mode` parameter at session startup and its permission restrictions are also guardrails against accidental misuse. They provide no hard security guarantees or sandbox isolation.

## Documentation

- Undocumented means unsupported. Do not write "X is not supported"; mention a limitation only when it is especially important.

## Development checks

Run checks for each affected module.

- Rust crates use `just check-crate <crate>`, `just clippy-crate <crate>`, and `just test-crate <crate>`. Use `just lint-crate-js <crate>` for JavaScript or TypeScript in a crate. Format the Rust workspace with `just fmt-rust` or verify formatting with `just fmt-check-rust`.
- Apps use `just check-dashboard`, `just check-cloud`, `just check-cowork`, and `just check-cron`. Use `just check-shared` for `apps/shared` and the apps workspace manifest.
- Client and npm packages use `just check-pi-client`, `just check-claude-client`, `just check-shared-client`, and `just check-npm-cli`.
- Each app and client entry above has a matching `fmt-*` recipe, including `fmt-shared` and `fmt-npm-cli`. Use `just lint-scripts` for repository scripts.

In a fresh worktree, generate the Dashboard WASM bindings with `scripts/build-dashboard-wasm` and Cloud translations with `(cd apps/cloud && bun run paraglide-js compile --project ./project.inlang)` before checking those apps.

## End-to-end validation

Run [Docker E2E](docs/docker-e2e.md) after relevant automated tests pass and before delivery when changes require full-chain validation; use frontend tests and browser validation for changes limited to presentation and local UI interactions.

## Runtime diagnostics

- For runtime diagnostics, use the global log files in the Pontia state directory (by default, `${PONTIA_HOME:-$HOME/.pontia}/state/`), including `runtime.log` and client hook logs such as `pi-hook.log`.

## Database definitions

- Database documents are final SQL schema snapshots, not descriptions of code behavior, workflows, or architecture. When adding a migration, update the corresponding database document in the same change.
- `docs/database/control-plane.md` for the local control-plane SQLite database; migrations live in `crates/pontia-storage-sqlite/migrations/`.
- `docs/database/cloud.md` for the cloud database; migrations live in `apps/shared/cloud-db/migrations/`.
