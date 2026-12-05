default:
    just --list

dev:
    ./scripts/dev.sh

dev-backend:
    SQLX_OFFLINE=true PONTIA_EXTERNAL_API_TOKEN=${PONTIA_EXTERNAL_API_TOKEN:-dev-token} cargo run -p pontiad

# Local Dashboard against mock API data; no pontiad required.
dev-dashboard:
    VITE_DASHBOARD_MODE=local bun run --cwd apps/dashboard dev

# Public Dashboard against a mock Pontia cloud and mock devices.
dev-dashboard-public:
    VITE_DASHBOARD_MODE=public bun run --cwd apps/dashboard dev

dev-cloud:
    bun run --cwd apps/cloud dev

install-local:
    ./scripts/install-local.sh

fmt:
    cargo fmt
    bun run --cwd apps/dashboard fmt
    bun run --cwd apps/cloud fmt
    bun run --cwd apps/cowork fmt
    bun run --cwd clients/pi fmt
    ./apps/node_modules/.bin/oxfmt clients/claude/src clients/claude/test
    ./apps/node_modules/.bin/oxfmt npm/cli/bin npm/cli/test
    ./apps/node_modules/.bin/oxfmt --no-error-on-unmatched-pattern apps/package.json "apps/shared/**/*"

fmt-check:
    cargo fmt --check
    bun run --cwd apps/dashboard fmt:check
    bun run --cwd apps/cloud fmt:check
    bun run --cwd apps/cowork fmt:check
    bun run --cwd clients/pi fmt:check
    ./apps/node_modules/.bin/oxfmt --check clients/claude/src clients/claude/test
    ./apps/node_modules/.bin/oxfmt --check npm/cli/bin npm/cli/test
    ./apps/node_modules/.bin/oxfmt --check --no-error-on-unmatched-pattern apps/package.json "apps/shared/**/*"

sqlx-prepare:
    ./scripts/sqlx-prepare.sh

lint:
    bun run --cwd apps/dashboard lint
    bun run --cwd apps/cloud lint
    bun run --cwd apps/cron lint
    bun run --cwd apps/cowork lint
    bun run --cwd clients/pi lint
    bun run --cwd clients/claude lint
    ./apps/node_modules/.bin/oxlint --deny-warnings crates npm scripts
    if [ -d apps/shared ]; then ./apps/node_modules/.bin/oxlint --deny-warnings apps/shared; fi

sqlx-prepare-check:
    ./scripts/sqlx-prepare.sh --check

sqlx-check:
    SQLX_OFFLINE=true cargo check --workspace --all-targets --all-features

macos-check:
    just macos-check-target aarch64-apple-darwin
    just macos-check-target x86_64-apple-darwin

[private]
macos-check-target target:
    docker run --rm --network host --security-opt label=disable \
        --mount type=bind,source="{{ justfile_directory() }}",target=/io,readonly \
        --mount type=volume,source=pontia-macos-cargo-registry,target=/usr/local/cargo/registry \
        --mount type=volume,source=pontia-macos-cargo-git,target=/usr/local/cargo/git \
        --mount type=volume,source=pontia-macos-rustup,target=/usr/local/rustup \
        --mount type=volume,source=pontia-macos-zig,target=/opt/pontia-zig \
        --mount type=volume,source=pontia-macos-target,target=/target \
        --workdir /io \
        --env CARGO_TARGET_DIR=/target \
        --env SQLX_OFFLINE=true \
        --env MACOSX_DEPLOYMENT_TARGET=13.5 \
        ghcr.io/rust-cross/cargo-zigbuild@sha256:d8313491ec5798de0633fdc1c5753761bff79967bea69076020dc78121b2cca8 \
        sh -c 'set -eu; zig_dir="/opt/pontia-zig/zig-$(uname -m)-linux-0.15.2"; if [ ! -x "$zig_dir/zig" ]; then curl -fsSL "https://ziglang.org/download/0.15.2/zig-$(uname -m)-linux-0.15.2.tar.xz" | tar -xJ -C /opt/pontia-zig; fi; export CARGO_ZIGBUILD_ZIG_PATH="$zig_dir/zig"; rustup toolchain install stable --profile minimal; rustup target add --toolchain stable "$1"; cargo +stable zigbuild --locked --target "$1" --package pontia --package pontiad' \
        sh "{{ target }}"

clippy:
    SQLX_OFFLINE=true cargo clippy --workspace --all-targets --all-features -- -D warnings

test:
    SQLX_OFFLINE=true cargo test --workspace
    bun run --cwd apps/cowork test

ts-check:
    bun run --cwd apps/dashboard check
    bun run --cwd apps/cloud check
    bun run --cwd apps/cron check
    bun run --cwd apps/cowork check
    bun run --cwd clients/pi check
    bun run --cwd clients/claude check

dashboard-test:
    bun run --cwd apps/dashboard test

pi-client-test:
    bun run --cwd clients/pi test

claude-client-test:
    bun run --cwd clients/claude test

npm-cli-test:
    cd npm/cli && node --test

claude-delivery-test:
    #!/usr/bin/env bash
    set -euo pipefail
    test_root=$(mktemp -d)
    trap 'rm -rf "$test_root"' EXIT
    bash scripts/pack-claude-client.sh "$test_root/claude-client.tgz"
    PONTIA_CLAUDE_TEST_PACKAGE="$test_root/claude-client.tgz" SQLX_OFFLINE=true cargo test -p pontia-client-claude --test delivery -- --ignored

check: fmt-check lint sqlx-check clippy test ts-check dashboard-test pi-client-test claude-client-test npm-cli-test

check-rust:
    cargo fmt --check
    ./apps/node_modules/.bin/oxlint --deny-warnings crates
    just sqlx-check clippy
    SQLX_OFFLINE=true cargo test --workspace

check-dashboard: (_check-app "dashboard")

check-cloud: (_check-app "cloud")

check-cowork: (_check-app "cowork")

check-cron: (_check-app "cron")

[private]
_check-app app:
    bun run --cwd apps/{{app}} fmt:check
    bun run --cwd apps/{{app}} lint
    bun run --cwd apps/{{app}} check
    bun run --cwd apps/{{app}} test

check-clients:
    bun run --cwd clients/pi fmt:check
    ./apps/node_modules/.bin/oxfmt --check clients/shared clients/claude/src clients/claude/test npm/cli/bin npm/cli/test
    bun run --cwd clients/pi lint
    bun run --cwd clients/claude lint
    ./apps/node_modules/.bin/oxlint --deny-warnings clients/shared npm/cli
    bun run --cwd clients/pi check
    bun run --cwd clients/claude check
    just pi-client-test claude-client-test npm-cli-test

[private]
check-shared:
    ./apps/node_modules/.bin/oxfmt --check --no-error-on-unmatched-pattern apps/package.json "apps/shared/**/*"
    ./apps/node_modules/.bin/oxlint --deny-warnings apps/shared

check-changed base="main":
    python3 scripts/check-changed.py {{quote(base)}}
