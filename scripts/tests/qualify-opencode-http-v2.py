#!/usr/bin/env python3
"""Hermetic driver test for scripts/qualify-opencode-http-v2.py.

Run: `effigy validate:opencode-http-v2-driver`, or `python3` this file.

The shipped-artifact selector exercises only the success path, so this test
covers the failure handling around it with fake child processes: a build-step
timeout reports its diagnostic and reaps the child's process group, a nonzero
build status propagates, and missing or ambiguous compiler-artifact output is
rejected instead of launching the wrong binary. It never touches Cargo, Oxide,
or the network.
"""

import importlib.util
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DRIVER = ROOT / "scripts" / "qualify-opencode-http-v2.py"


def load_driver():
    spec = importlib.util.spec_from_file_location("qualify_opencode_http_v2", DRIVER)
    driver = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(driver)
    return driver


driver = load_driver()


def artifact(package, executable, test=True):
    return json.dumps(
        {
            "reason": "compiler-artifact",
            "package_id": f"path+file:///checkout#{package}@0.8.0",
            "target": {"name": package.replace("-", "_")},
            "profile": {"test": test},
            "executable": executable,
        }
    )


class DriverTest(unittest.TestCase):
    def test_select_returns_matching_executable(self):
        package = "swallowtail-adapter-opencode"
        binary = "/tmp/swallowtail_adapter_opencode-abc123"
        build_output = "\n".join(
            [
                "not json at all",
                json.dumps({"reason": "build-finished", "success": True}),
                artifact("swallowtail-core", "/tmp/other-xyz", test=True),
                artifact(package, "/tmp/rlib-only", test=False),
                artifact(package, None, test=True),
                artifact(package, binary, test=True),
            ]
        )
        self.assertEqual(driver.select_shipped_test_executable(build_output), binary)

    def test_select_missing_executable_exits(self):
        build_output = "\n".join(
            [
                json.dumps({"reason": "build-finished", "success": True}),
                artifact("swallowtail-core", "/tmp/other-xyz", test=True),
            ]
        )
        with self.assertRaises(SystemExit) as outcome:
            driver.select_shipped_test_executable(build_output)
        self.assertEqual(
            outcome.exception.code,
            "shipped-test build produced no test executable",
        )

    def test_select_ambiguous_executable_fails(self):
        package = "swallowtail-adapter-opencode"
        build_output = "\n".join(
            [
                artifact(package, "/tmp/first-abc", test=True),
                artifact(package, "/tmp/second-def", test=True),
            ]
        )
        with self.assertRaises(AssertionError) as outcome:
            driver.select_shipped_test_executable(build_output)
        self.assertIn("ambiguous", str(outcome.exception))

    def test_guarded_success_captures_stdout(self):
        status, output = driver.run_guarded(
            [sys.executable, "-c", "print('proof-marker')"],
            os.environ,
            30,
            "fake build",
            capture_stdout=True,
        )
        self.assertEqual((status, output), (0, "proof-marker\n"))

    def test_build_nonzero_status_propagates(self):
        with self.assertRaises(SystemExit) as outcome:
            driver.build_shipped_test_binary(
                [sys.executable, "-c", "raise SystemExit(3)"], os.environ
            )
        self.assertEqual(outcome.exception.code, 3)

    def test_guarded_timeout_diagnoses_and_reaps_child(self):
        with tempfile.TemporaryDirectory(
            prefix="swallowtail-opencode-driver-"
        ) as directory:
            pid_file = Path(directory) / "child.pid"
            child_code = (
                "import os, time; "
                f"open({str(pid_file)!r}, 'w').write(str(os.getpid())); "
                "time.sleep(60)"
            )
            with self.assertRaises(SystemExit) as outcome:
                driver.run_guarded(
                    [sys.executable, "-c", child_code],
                    os.environ,
                    2,
                    "fake build",
                    capture_stdout=True,
                )
            self.assertEqual(outcome.exception.code, "fake build timed out after 2s")
            child_pid = int(pid_file.read_text())
            with self.assertRaises(ProcessLookupError):
                os.kill(child_pid, 0)


if __name__ == "__main__":
    unittest.main(verbosity=2)
