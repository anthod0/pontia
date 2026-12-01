"""Check OpenCode control and recovery using a real OpenAI model.

scripts/docker-e2e run sh -c 'scripts/docker-e2e compose exec -T device python3 - < docker/e2e/opencode-session.py'
"""

import json
from pathlib import Path
import subprocess
import threading
import time
import tomllib
import urllib.error
import urllib.request
import uuid


MODEL = "openai/gpt-5.4-mini"
TIMEOUT = 180


def wait_for(description, check, timeout=TIMEOUT):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = check()
        if result:
            return result
        time.sleep(0.5)
    raise TimeoutError(description)


class Api:
    def __init__(self):
        config = tomllib.loads(Path("/home/e2e/.pontia/config.toml").read_text())
        self.headers = {
            "Authorization": "Bearer " + config["external_api_token"],
            "Content-Type": "application/json",
        }

    def request(
        self, path, payload=None, method=None, idempotent=False, retry_unavailable=False
    ):
        headers = self.headers.copy()
        if idempotent:
            headers["Idempotency-Key"] = uuid.uuid4().hex
        request = urllib.request.Request(
            "http://127.0.0.1:8080/api/v1/" + path,
            headers=headers,
            method=method,
            data=None if payload is None else json.dumps(payload).encode(),
        )
        deadline = time.monotonic() + TIMEOUT
        while True:
            try:
                with urllib.request.urlopen(request, timeout=TIMEOUT) as response:
                    return json.load(response)["data"]
            except urllib.error.HTTPError as error:
                if retry_unavailable and error.code == 503 and time.monotonic() < deadline:
                    error.close()
                    time.sleep(0.5)
                    continue
                raise AssertionError(
                    f"{request.get_method()} {path} failed with {error.code}: "
                    f"{error.read().decode(errors='replace')}"
                ) from error

    def stream(self, session_id):
        return urllib.request.urlopen(
            urllib.request.Request(
                f"http://127.0.0.1:8080/api/v1/sessions/{session_id}/live-output/stream",
                headers=self.headers,
            ),
            timeout=TIMEOUT,
        )


class LiveOutput:
    def __init__(self, api, session_id):
        self.api = api
        self.session_id = session_id
        self.events = []
        self.ready = threading.Event()
        self.failure = None
        self.thread = threading.Thread(target=self._read, daemon=True)

    def start(self):
        self.thread.start()
        if not self.ready.wait(10):
            raise TimeoutError("Live output stream did not connect")

    def _read(self):
        try:
            with self.api.stream(self.session_id) as response:
                self.ready.set()
                for raw in response:
                    line = raw.decode().strip()
                    if line.startswith("data: "):
                        self.events.append(json.loads(line.removeprefix("data: ")))
        except Exception as error:
            self.failure = error
            self.ready.set()

    def has_update(self, kind):
        return any(
            update.get("type") == kind
            for event in self.events
            for update in event.get("updates", [])
        )


def session_detail(api, session_id):
    return api.request(f"sessions/{session_id}")["session"]


def wait_session(api, session_id, *states):
    return wait_for(
        f"Session {session_id} did not enter {states}",
        lambda: (detail if (detail := session_detail(api, session_id))["state"] in states else None),
    )


def send(api, session_id, prompt, retry_unavailable=False):
    previous = session_detail(api, session_id)["current_turn_id"]
    result = api.request(
        f"sessions/{session_id}/messages",
        {"input": prompt, "mode": "immediate"},
        idempotent=True,
        retry_unavailable=retry_unavailable,
    )
    assert result["delivery"]["status"] == "delivered", result

    def started():
        detail = session_detail(api, session_id)
        turn = detail["current_turn_id"]
        return turn if turn and turn != previous else None

    return wait_for(f"Session {session_id} did not start a Turn", started)


def wait_turn(api, session_id, turn_id, expected):
    def finished():
        turn = api.request(f"sessions/{session_id}/turns/{turn_id}")["turn"]
        if turn["state"] == expected:
            return turn
        if turn["state"] in ("completed", "failed", "interrupted"):
            raise AssertionError(
                f"Turn {turn_id} ended as {turn['state']}, expected {expected}"
            )
        return None

    return wait_for(f"Turn {turn_id} did not end as {expected}", finished)


def timeline(api, session_id):
    return api.request(
        f"sessions/{session_id}/turns/timeline?direction=forward"
    )["items"]


def timeline_contains(api, session_id, marker, role="assistant"):
    return any(
        item["role"] == role and marker in item.get("content_preview", "")
        for item in timeline(api, session_id)
    )


def wait_compaction(api, session_id, operation_id):
    def completed():
        events = api.request(f"sessions/{session_id}/events")["events"]
        matching = [
            event for event in events
            if event["type"].startswith("session.compaction_")
            and event["payload"].get("operation_id") == operation_id
        ]
        failed = next((event for event in matching if event["type"] == "session.compaction_failed"), None)
        if failed:
            raise AssertionError(f"OpenCode compaction failed: {failed['payload']}")
        return next(
            (event for event in matching if event["type"] == "session.compaction_completed"),
            None,
        )

    return wait_for("OpenCode compaction did not complete", completed)


def main():
    assert Path("/run/secrets/openai-api-key").read_text().strip(), "OpenAI API key is empty"
    subprocess.run(["opencode", "service", "status"], check=True, capture_output=True)
    models = subprocess.run(
        ["opencode", "models"], check=True, capture_output=True, text=True
    ).stdout.splitlines()
    assert MODEL in models, f"{MODEL} is not available in OpenCode"
    version = subprocess.run(
        ["opencode", "--version"], check=True, capture_output=True, text=True
    ).stdout.strip()
    print(f"OpenCode {version}, model {MODEL}")

    api = Api()
    workspace = api.request("workspaces", {"root_id": "e2e"})["workspace"]["canonical_path"]
    marker = uuid.uuid4().hex[:12]
    result = Path(workspace) / f"opencode-{marker}.txt"
    session_id = api.request("sessions", {
        "client_type": "opencode",
        "workspace": workspace,
        "model": MODEL,
        "mode": "yolo",
    })["session"]["session_id"]
    detail = wait_session(api, session_id, "idle")
    assert detail["client_type"] == "opencode" and detail["model"] == MODEL

    first = send(
        api,
        session_id,
        f"Use the shell tool to write exactly {marker} followed by a newline to {result}. "
        f"Then reply with exactly {marker}.",
    )
    output = LiveOutput(api, session_id)
    output.start()
    wait_turn(api, session_id, first, "completed")
    assert result.read_text().strip() == marker
    assert wait_for(
        "Live output did not stream assistant text",
        lambda: output.has_update("assistant_text_delta"),
        timeout=15,
    )
    assert timeline_contains(api, session_id, marker)
    print(f"PASS {first}: OpenAI output streamed, shell tool completed, history recorded")

    steer_marker = "STEER-" + marker
    steered = send(
        api,
        session_id,
        "Use the shell tool to run `sleep 8`, then reply with exactly ORIGINAL.",
    )
    wait_session(api, session_id, "busy")
    steered_delivery = api.request(
        f"sessions/{session_id}/messages",
        {"input": f"Replace the planned reply with exactly {steer_marker}.", "mode": "immediate"},
        idempotent=True,
    )
    assert steered_delivery["delivery"]["status"] == "delivered", steered_delivery
    wait_turn(api, session_id, steered, "completed")
    assert timeline_contains(api, session_id, steer_marker)
    assert timeline_contains(api, session_id, steer_marker, role="user")
    print(f"PASS {steered}: follow-up input steered the active Turn")

    interrupted = send(
        api,
        session_id,
        "Use the shell tool to run `sleep 30`, then reply with exactly TOO-LATE.",
    )
    wait_session(api, session_id, "busy")
    time.sleep(1)
    api.request(f"sessions/{session_id}/turns/{interrupted}/interrupt", {}, idempotent=True)
    wait_turn(api, session_id, interrupted, "interrupted")
    print(f"PASS {interrupted}: active OpenCode Turn interrupted")

    compacted = api.request(f"sessions/{session_id}/compact", {}, idempotent=True)
    assert compacted["accepted"] is True
    wait_compaction(api, session_id, compacted["operation_id"])
    wait_session(api, session_id, "idle", "interrupted")
    print(f"PASS {compacted['operation_id']}: native history compacted")

    subprocess.run(["opencode", "service", "stop"], check=True, capture_output=True)
    recalled = send(
        api,
        session_id,
        f"What code did you write to {result}? Reply with exactly that code and use no tools.",
        retry_unavailable=True,
    )
    wait_turn(api, session_id, recalled, "completed")
    subprocess.run(["opencode", "service", "status"], check=True, capture_output=True)
    assert timeline_contains(api, session_id, marker)
    print(f"PASS {recalled}: Pontia restarted OpenCode and preserved native history")

    api.request(f"sessions/{session_id}/exit", {})
    assert session_detail(api, session_id)["state"] == "exited"
    api.request(f"sessions/{session_id}/resume", {})
    wait_session(api, session_id, "idle", "interrupted")
    assert timeline_contains(api, session_id, marker)
    print(f"PASS {session_id}: Session exited, resumed, and retained history on {MODEL}")


if __name__ == "__main__":
    main()
