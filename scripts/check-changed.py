"""Run module checks for changed paths, relative to the current worktree root."""

import os
import subprocess
import sys
from fnmatch import fnmatchcase


def git(*args):
    return subprocess.check_output(["git", *args])


def changed_paths(base):
    revision = git("rev-parse", "--verify", "--end-of-options", f"{base}^{{commit}}").decode().strip()
    diff = ["diff", "--no-renames", "--name-only", "-z"]
    for output in (
        git(*diff, f"{revision}...HEAD", "--"),
        git(*diff, "--cached", "--"),
        git(*diff, "--"),
        git("ls-files", "--others", "--exclude-standard", "-z"),
    ):
        yield from (os.fsdecode(path) for path in output.split(b"\0") if path)


def checks_for(path):
    # Specific cross-module inputs precede the directory defaults.
    for pattern, scopes in (
        ("crates/pontia-client-*/dashboard.ts", ("rust", "dashboard")),
        ("crates/pontia-e2e/*", ("rust", "dashboard")),
        ("crates/pontia/tests/fixtures/profile-templates/*", ("rust", "cloud")),
        ("clients/pi/test/control-server.mjs", ("clients", "rust")),
        ("apps/cloud/static/logo.svg", ("cloud", "dashboard")),
        ("apps/shared/cloud-auth/*", ("shared", "cloud", "cowork")),
        ("apps/shared/cloud-db/*", ("shared", "cloud", "cowork", "cron")),
        ("apps/shared/cowork-contract/*", ("shared", "cloud", "cowork", "dashboard")),
        ("apps/shared/remote-access-core/*", ("shared", "cloud", "dashboard")),
        ("Cargo.toml", ("rust",)),
        ("Cargo.lock", ("rust",)),
        (".cargo/*", ("rust",)),
        ("crates/*", ("rust",)),
        ("clients/*", ("clients",)),
        ("npm/cli/*", ("clients",)),
        ("apps/dashboard/*", ("dashboard",)),
        ("apps/cloud/*", ("cloud",)),
        ("apps/cowork/*", ("cowork",)),
        ("apps/cron/*", ("cron",)),
        ("docs/*", ()),
        ("AGENTS.md", ()),
        ("README*.md", ()),
        ("CHANGELOG.md", ()),
    ):
        if fnmatchcase(path, pattern):
            return scopes
    return ("full",)


def main(base):
    scopes = {scope for path in changed_paths(base) for scope in checks_for(path)}
    recipes = ["check"] if "full" in scopes else [f"check-{s}" for s in sorted(scopes)]
    print("Checks:", " ".join(recipes) or "none", flush=True)
    if recipes:
        os.execvp("just", ["just", *recipes])


if __name__ == "__main__":
    main(sys.argv[1])
