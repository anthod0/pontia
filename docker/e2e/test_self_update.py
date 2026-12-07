"""Run inside a network-isolated Docker container with release-keyed pontia and pontiad."""

import concurrent.futures
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time
import unittest
import urllib.error
import urllib.request


@unittest.skipUnless(os.environ.get("PONTIA_SELF_UPDATE_TEST_BIN"), "requires release-keyed test binaries")
class SelfUpdateTest(unittest.TestCase):
    def setUp(self):
        self.assertTrue(Path("/.dockerenv").exists())
        self.assertEqual(set(os.listdir("/sys/class/net")), {"lo"})
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.root = Path(root.name)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.home = self.root / "data"
        self.home.mkdir()
        self.home.joinpath("config.toml").write_text(
            'external_api_token = "fixture"\nbind_addr = "127.0.0.1:8765"\nrun_migrations = true\n'
        )
        source = Path(os.environ["PONTIA_SELF_UPDATE_TEST_BIN"]).resolve()
        self.real_bin = self.root / "release"
        self.real_bin.mkdir()
        for name in ("pontia", "pontiad"):
            shutil.copy2(source / name, self.real_bin / name)
        os.link(self.real_bin / "pontiad", self.bin / "pontiad")
        # Hold the spawned launcher before exec so simultaneous POSTs and daemon
        # restarts can be tested without relying on download timing.
        launcher = self.bin / "pontia"
        launcher.write_text(
            '#!/bin/sh\n'
            'echo $$ > "$PONTIA_HOME/$2.pid"\n'
            'kill -STOP $$\n'
            'exec "$FIXTURE_RELEASE/pontia" "$@"\n'
        )
        launcher.chmod(0o700)
        self.daemon = None
        self.addCleanup(self.stop)

    def start(self, managed):
        env = dict(os.environ, PONTIA_HOME=str(self.home), FIXTURE_RELEASE=str(self.real_bin))
        env["PONTIA_SHELL_ENV"] = "off"
        if managed:
            env["INVOCATION_ID"] = "phase2-fixture"
        else:
            env.pop("INVOCATION_ID", None)
        self.daemon = subprocess.Popen([self.bin / "pontiad"], env=env)
        for _ in range(200):
            self.assertIsNone(self.daemon.poll())
            try:
                if self.request("GET", "version")[0] == 200:
                    return
            except urllib.error.URLError:
                pass
            time.sleep(0.05)
        self.fail("daemon did not become ready")

    def stop(self):
        if self.daemon and self.daemon.poll() is None:
            self.daemon.terminate()
            self.daemon.wait(timeout=20)

    def request(self, method, path, authenticated=True):
        headers = {"Authorization": "Bearer fixture"} if authenticated else {}
        request = urllib.request.Request("http://127.0.0.1:8765/api/v1/system/" + path,
                                         headers=headers, method=method)
        try:
            response = urllib.request.urlopen(request, timeout=5)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            return response.status, json.load(response)

    def launcher(self, operation):
        path = self.home / (operation + ".pid")
        for _ in range(200):
            if path.exists() and path.read_text().strip():
                pid = int(path.read_text())
                if Path(f"/proc/{pid}/stat").read_text().split(") ")[1].startswith("T"):
                    return pid
            time.sleep(0.025)
        self.fail("detached launcher did not stop")

    def failed(self, operation):
        for _ in range(400):
            status, body = self.request("GET", "update/" + operation)
            self.assertEqual(status, 200)
            if body["operation"]["status"] == "failed":
                self.assertIsNotNone(body["operation"]["finished_at"])
                self.assertTrue(body["operation"]["error"])
                return body["operation"]
            time.sleep(0.05)
        self.fail("operation did not finish")

    def test_restart_recovery_and_retry(self):
        self.start(managed=False)
        self.assertEqual(self.request("POST", "update", False)[0], 401)
        self.assertEqual(self.request("POST", "update")[0], 422)
        self.stop()
        self.start(managed=True)
        self.assertTrue(self.request("GET", "version")[1]["can_self_update"])
        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            results = list(pool.map(lambda _: self.request("POST", "update"), range(2)))
        self.assertEqual(sorted(status for status, _ in results), [202, 409])
        operation = next(body["operation"] for status, body in results if status == 202)
        first = operation["operation_id"]
        pid = self.launcher(first)
        self.assertEqual(os.getsid(pid), pid)
        self.assertEqual(self.request("GET", "update/" + first, False)[0], 401)
        self.stop()
        self.start(managed=True)
        self.assertEqual(self.request("GET", "version")[1]["update_operation"], operation)
        os.kill(pid, signal.SIGKILL)
        interrupted = self.failed(first)
        status, body = self.request("POST", "update")
        self.assertEqual(status, 202)
        second = body["operation"]["operation_id"]
        self.assertNotEqual(first, second)
        os.kill(self.launcher(second), signal.SIGCONT)
        failed = self.failed(second)
        self.assertEqual(failed["phase"], "preparing")
        self.assertIn("get.pontia.dev/channels/stable.json", failed["error"])
        self.stop()
        self.start(managed=True)
        self.assertEqual(self.request("GET", "update/" + first)[1]["operation"], interrupted)
        self.assertEqual(self.request("GET", "version")[1]["update_operation"], failed)


if __name__ == "__main__":
    unittest.main()
