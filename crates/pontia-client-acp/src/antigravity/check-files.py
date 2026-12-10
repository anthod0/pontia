import json
import sys


def allowed(event):
    call = event["toolCall"]
    if call["name"] in ("read_file", "run_command"):
        return True
    if call["name"] not in ("write_file", "edit_file"):
        return False

    raw = call["args"]["Path"]
    return allowed_path(Path(__file__).parents[1].resolve(strict=True), event["cwd"], raw)


try:
    approved = allowed(json.load(sys.stdin))
except (KeyError, OSError, RuntimeError, TypeError, ValueError):
    approved = False

print(json.dumps({"decision": "auto_approve"} if approved else {
    "decision": "deny", "reason": "Bot file tools can only write within the bound directory."
}))
