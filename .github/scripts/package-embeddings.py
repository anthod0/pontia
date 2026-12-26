#!/usr/bin/env python3
"""Stage the semantic/31/ R2 tree on the same signing Mac as Pontia.pkg."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess

release = runpy.run_path(str(Path(__file__).with_name("publish-release.py")))
API = 31
MODEL = "embeddinggemma-300m-q4"


def package(model, runtimes, output):
    root = output / "semantic" / str(API)
    root.mkdir(parents=True)
    artifacts = {}
    checksums = []

    def stage(source, name, sign=False):
        dest = root / name
        dest.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(source, dest)
        if sign:
            identity = os.environ["MACOS_APPLICATION_IDENTITY"]
            if not identity.strip() or identity == "-":
                raise ValueError("Pontia Developer ID Application identity required")
            subprocess.run(["codesign", "--force", "--options", "runtime", "--timestamp",
                            "--sign", identity, dest], check=True)
            subprocess.run(["codesign", "--verify", "--strict", dest], check=True)
        size = dest.stat().st_size
        if not size:
            raise ValueError(f"Empty asset: {source}")
        with dest.open("rb") as stream:
            checksum = hashlib.file_digest(stream, "sha256").hexdigest()
        url = f"{release['ORIGIN']}/semantic/{API}/{name}"
        artifacts[name] = {"url": url, "sha256": checksum, "size": size}
        checksums.append(f"{checksum}  {name}\n")

    for name in ("model_q4.onnx", "model_q4.onnx_data", "tokenizer.json",
                 "GEMMA_TERMS_OF_USE.txt", "NOTICE"):
        stage(model / name, f"{MODEL}/{name}")
    for target in release["CONTROL_PLANE_TARGETS"]:
        mac = target.endswith("apple-darwin")
        name = "libonnxruntime.dylib" if mac else "libonnxruntime.so"
        stage(runtimes / target / name, f"{target}/{name}", sign=mac)

    manifest = {"schema_version": 1, "model": MODEL, "ort_api_version": API, "artifacts": artifacts}
    (root / "SHA256SUMS").write_text("".join(checksums))
    release["sign_manifest"](root, json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path, help="Q4 files, tokenizer.json, official GEMMA_TERMS_OF_USE.txt and NOTICE with source and prohibited uses")
    parser.add_argument("runtimes", type=Path, help="one subdirectory per target triple with libonnxruntime.so or .dylib")
    parser.add_argument("output", type=Path, help="R2 staging root")
    args = parser.parse_args()
    package(args.model, args.runtimes, args.output)
