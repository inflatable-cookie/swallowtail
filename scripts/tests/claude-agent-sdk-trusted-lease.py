"""Test the owned endpoint, gate and stdio host before original jobs."""

import importlib.util
import shutil
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "trusted", ROOT / "scripts/claude-agent-sdk-trusted-native.py"
)
T = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(T)


class LeaseTests(unittest.TestCase):
    def test_owned_projected_session(self):
        for mode in ("fake", "fake-late-stdio", "fake-local-only"):
            with (
                self.subTest(mode=mode),
                tempfile.TemporaryDirectory(prefix="trusted-lease-") as temp,
            ):
                root = Path(temp).resolve()
                row = {
                    "sdk": str(root / "absent-sdk"),
                    "native": str(root / "absent-native"),
                }
                receipt = T.LEASE.run(
                    T.case, root, row, Path(shutil.which("node")), mode
                )
                self.assertNotIn("failure", receipt, receipt)


if __name__ == "__main__":
    unittest.main()
