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

fmt-rust:
    cargo fmt --all

fmt-check-rust:
    cargo fmt --all --check

check-crate $crate:
    SQLX_OFFLINE=true cargo check -p "$crate" --all-targets --all-features

test-rust: (_test-rust "--workspace")

test-crate crate: (_test-rust "-p" crate)

[positional-arguments]
[private]
_test-rust +args:
    #!/usr/bin/env bash
    set -euo pipefail
    export SQLX_OFFLINE=true
    if command -v cargo-nextest >/dev/null; then
        nextest_args=()
        if [[ $1 == -p ]]; then
            nextest_args+=(--no-tests=pass)
        fi
        cargo nextest run "$@" "${nextest_args[@]}"
        cargo test "$@" --doc
    else
        cargo test "$@"
    fi

clippy-crate $crate:
    SQLX_OFFLINE=true cargo clippy -p "$crate" --all-targets --all-features -- -D warnings

lint-crate-js $crate:
    ./apps/node_modules/.bin/oxlint --deny-warnings "crates/$crate"

lint-scripts:
    ./apps/node_modules/.bin/oxlint --deny-warnings scripts

sqlx-prepare:
    ./scripts/sqlx-prepare.sh

sqlx-prepare-check:
    ./scripts/sqlx-prepare.sh --check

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

claude-delivery-test:
    #!/usr/bin/env bash
    set -euo pipefail
    test_root=$(mktemp -d)
    trap 'rm -rf "$test_root"' EXIT
    bash scripts/pack-claude-client.sh "$test_root/claude-client.tgz"
    PONTIA_CLAUDE_TEST_PACKAGE="$test_root/claude-client.tgz" SQLX_OFFLINE=true cargo test -p pontia-client-claude --test delivery -- --ignored

fmt-dashboard:
    bun run --cwd apps/dashboard fmt

check-dashboard: (_check-app "dashboard")

fmt-cloud:
    bun run --cwd apps/cloud fmt

check-cloud: (_check-app "cloud")

fmt-cron:
    bun run --cwd apps/cron fmt

check-cron: (_check-app "cron")

fmt-relay:
    bun run --cwd apps/relay fmt

check-relay: (_check-app "relay")

[private]
_check-app app:
    bun run --cwd apps/{{app}} fmt:check
    bun run --cwd apps/{{app}} lint
    bun run --cwd apps/{{app}} check
    bun run --cwd apps/{{app}} test

fmt-shared:
    ./apps/node_modules/.bin/oxfmt apps/package.json apps/shared

check-shared:
    ./apps/node_modules/.bin/oxfmt --check apps/package.json apps/shared
    ./apps/node_modules/.bin/oxlint --deny-warnings apps/shared

check-clients: check-shared-client check-claude-client check-pi-client

fmt-pi-client:
    bun run --cwd clients/pi fmt

check-pi-client:
    bun run --cwd clients/pi fmt:check
    bun run --cwd clients/pi lint
    bun run --cwd clients/pi check
    just pi-client-test

fmt-claude-client:
    ./clients/node_modules/.bin/oxfmt clients/claude/src clients/claude/test

check-claude-client:
    ./clients/node_modules/.bin/oxfmt --check clients/claude/src clients/claude/test
    bun run --cwd clients/claude lint
    bun run --cwd clients/claude check
    just claude-client-test

fmt-shared-client:
    ./clients/node_modules/.bin/oxfmt clients/package.json clients/shared clients/tests

check-shared-client:
    ./clients/node_modules/.bin/oxfmt --check clients/package.json clients/shared clients/tests
    ./clients/node_modules/.bin/oxlint --deny-warnings clients/shared clients/tests
    bun test clients/tests

fmt-npm-cli:
    ./apps/node_modules/.bin/oxfmt npm/cli/bin npm/cli/test

check-npm-cli:
    ./apps/node_modules/.bin/oxfmt --check npm/cli/bin npm/cli/test
    ./apps/node_modules/.bin/oxlint --deny-warnings npm/cli
    just npm-cli-test

dashboard-test:
    bun run --cwd apps/dashboard test

pi-client-test:
    bun run --cwd clients/pi test

claude-client-test:
    bun run --cwd clients/claude test

npm-cli-test:
    cd npm/cli && node --test
