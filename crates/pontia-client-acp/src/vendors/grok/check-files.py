import json
import sys


def allowed(event):
    name = event["toolName"]
    if name in ("read_file", "run_terminal_cmd", "run_terminal_command"):
        return True
    if name != "search_replace" or event["toolInputTruncated"] is not False:
        return False
    args = event["toolInput"]
    # This profile's search_replace creates and edits exactly one file.
    if not isinstance(args, dict) or args.keys() - {"file_path", "old_string", "new_string", "replace_all"}:
        return False
    if not all(isinstance(args.get(key), str) for key in ("file_path", "old_string", "new_string")):
        return False
    if args["file_path"].startswith("file:"):
        return False
    return allowed_path(Path(__file__).parents[1].resolve(strict=True), event["cwd"], args["file_path"])


try:
    approved = allowed(json.load(sys.stdin))
except (KeyError, OSError, RuntimeError, TypeError, ValueError):
    approved = False

print(json.dumps({"decision": "allow"} if approved else {
    "decision": "deny", "reason": "Bot file tools can only write within the bound directory."
}))
