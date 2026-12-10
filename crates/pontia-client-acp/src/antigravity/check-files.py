import json
import os
import sys
from pathlib import Path


def allowed(event):
    call = event["toolCall"]
    if call["name"] in ("read_file", "run_command"):
        return True
    if call["name"] not in ("write_file", "edit_file"):
        return False

    raw = call["args"]["Path"]
    if not isinstance(raw, str) or not raw.strip() or raw.startswith("~"):
        return False
    root = Path(__file__).parents[1].resolve(strict=True)
    target = Path(raw)
    cwd = Path(event["cwd"])
    if not cwd.is_absolute() or not cwd.is_dir():
        return False
    target = cwd / target
    if not within_root(root, target, raw):
        return False
    # Also cover clients that clean dot segments before opening the file.
    return ".." not in target.parts or within_root(root, Path(os.path.normpath(target)), raw)


def within_root(root, target, raw):
    current = Path(target.anchor)
    new_path = False
    directory = True
    for component in target.parts[1:]:
        if not directory:
            return False
        if component == "..":
            current = current.parent
            if new_path and not current.is_relative_to(root):
                return False
            continue
        current /= component
        try:
            current.lstat()
        except FileNotFoundError:
            new_path = True
            if not current.parent.is_relative_to(root):
                return False
        else:
            # Strict resolution rejects dangling and looping links before later '..'.
            current = current.resolve(strict=True)
            directory = current.is_dir()
    if not directory and raw.endswith(("/", "/.")):
        return False
    return current.is_relative_to(root)


try:
    approved = allowed(json.load(sys.stdin))
except (KeyError, OSError, RuntimeError, TypeError, ValueError):
    approved = False

print(json.dumps({"decision": "auto_approve"} if approved else {
    "decision": "deny", "reason": "Bot file tools can only write within the bound directory."
}))
