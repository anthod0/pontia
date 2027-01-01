"""Exercise built-in profiles through Bot, Workflow, and Schedule flows.

scripts/docker-e2e run sh -c 'scripts/docker-e2e compose exec -T device python3 - < docker/e2e/builtin-agent-profiles.py'
"""

import json
from pathlib import Path
import time
import tomllib
import urllib.parse
import urllib.request
import uuid


def wait_for(description, check):
    deadline = time.monotonic() + 120
    while time.monotonic() < deadline:
        result = check()
        if result:
            return result
        time.sleep(0.5)
    raise TimeoutError(description)


def main():
    config = tomllib.loads(Path("/home/e2e/.pontia/config.toml").read_text())
    headers = {
        "Authorization": "Bearer " + config["external_api_token"],
        "Content-Type": "application/json",
    }

    def request(path, payload=None, method=None):
        request_headers = headers.copy()
        if path.startswith("sessions/") and path.endswith("/messages") and payload is not None:
            request_headers["Idempotency-Key"] = uuid.uuid4().hex
        req = urllib.request.Request(
            urllib.parse.urljoin("http://127.0.0.1:8080/api/v1/", path),
            headers=request_headers,
            method=method,
            data=None if payload is None else json.dumps(payload).encode(),
        )
        with urllib.request.urlopen(req, timeout=60) as response:
            result = json.load(response)
            return result if path.startswith("sessions/overview?") else result["data"]

    marker = uuid.uuid4().hex[:12]
    workspace = request("workspaces", {"root_id": "e2e"})["workspace"]
    bot, bot_session = check_pi_helper(request, marker)
    check_codex_workflow(request, marker, workspace, bot_session)
    check_pi_schedule(request, marker, workspace, bot)


def check_pi_helper(request, marker):
    clients = request("bots/clients")["clients"]
    assert any(client["client_type"] == "pi" for client in clients), clients
    assert any(client["client_type"] == "acp" and client["client_key"] == "grok"
               for client in clients), clients

    bot = request("bots", {
        "client_type": "acp",
        "client_key": "grok",
        "model": "gpt-4o-mini",
        "name": "Built-in profiles E2E",
    })["bot"]
    path = "bots/" + bot["bot_id"]
    answer = "PI-" + marker
    command = (
        f"pontia bot helper create --temporary builtin-{marker} --preset-id pi "
        "--title 'Pi default helper' --description 'Run the E2E marker task' "
        f"--message 'Reply with exactly {answer}. Do not use tools.'"
    )
    request(path + "/messages", {
        "content": f"Run this command exactly once: {command}. Leave the helper open."
    })

    helper = wait_for(
        "Bot did not create the Pi helper",
        lambda: next(iter(request(path + "/deletion-blockers")["helpers"]), None),
    )
    session_id = helper["session_id"]
    assert helper["client_type"] == "pi", helper

    def completed():
        detail = request("sessions/" + session_id)["session"]
        if detail["state"] == "idle" and detail["model"]:
            return detail
        if detail["state"] in ("error", "exited"):
            raise AssertionError(detail)

    detail = wait_for("Pi helper did not complete its initial task", completed)
    assert detail["client_type"] == "pi", detail
    assert detail["workspace_id"] is None, detail
    assert detail["workspace"] == f"/home/e2e/.pontia/workspace/builtin-{marker}", detail
    sessions = request("sessions/overview?sections=list")["groups"]["list"]["sessions"]
    assert any(row["session_id"] == session_id for row in sessions), sessions
    assert not Path("/home/e2e/Pontia").exists()
    print(
        f'{session_id} ran the built-in Pi profile with client default model {detail["model"]}',
        flush=True,
    )
    bot_session = request(path + "/messages")["bot"]["current_session_id"]
    return bot, bot_session


def check_codex_workflow(request, marker, workspace, bot_session):
    workflow_id = "wf_builtin_" + marker
    created = request("/local/workflows", {
        "session_id": bot_session,
        "runtime_id": None,
        "workflow_id": workflow_id,
        "title": "Built-in Codex profile",
        "cwd": workspace["canonical_path"],
        "nodes": [{
            "id": "codex",
            "phase": "Validation",
            "title": "Validate Codex profile",
            "instructions": f"Reply with exactly {marker}. Do not use tools.",
            "execution_profile_id": "codex",
        }],
    })
    assert created["workflow_id"] == workflow_id, created

    def details():
        workflow = request(f"workflows/{workflow_id}/context")["context"]["workflow"]
        node, = workflow["nodes"]
        if node["session_id"]:
            return workflow, node

    workflow, node = wait_for("Codex Workflow node details were not available", details)
    assert node["execution_profile_id"] == "codex", node
    assert node["execution_profile_name"] == "Codex", node
    assert node["client_type"] == "codex", node
    assert node["client_key"] == "default", node
    print(
        f'{workflow_id} exposed Codex details for Session {node["session_id"]}',
        flush=True,
    )


def check_pi_schedule(request, marker, workspace, bot):
    schedule_id = request("/local/schedules", {
        "disabled": True,
        "cron_expr": "0 9 * * *",
        "profile_id": "pi",
        "workspace_id": workspace["workspace_id"],
        "prompt": "Scheduled built-in profile " + marker,
        "delivery_target_kind": "bot",
        "delivery_target_id": bot["bot_id"],
    })
    schedule = request("schedules/" + schedule_id)
    assert schedule["profile_id"] == "pi", schedule
    assert schedule["profile_name"] == "Pi", schedule
    print(f"{schedule_id} displayed the built-in Pi profile name", flush=True)


if __name__ == "__main__":
    main()
