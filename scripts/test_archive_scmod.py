"""SCMOD archive/install regression tests; all fixtures live in project tmp/."""
import importlib.util
import json
import pathlib
import unittest
import uuid
from unittest.mock import patch

ROOT = pathlib.Path(__file__).resolve().parents[1]


class ScmodInstallTests(unittest.TestCase):
    def setUp(self):
        spec = importlib.util.spec_from_file_location("archive_fixture", ROOT / "scripts/archive_test_package.py")
        self.module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.module)
        self.base = ROOT / "tmp/scmod-install-20261203" / ("python-" + uuid.uuid4().hex)
        self.directory = self.base / "SimCityData"
        self.directory.mkdir(parents=True)

    def plan(self, payload, owner="org.example.test"):
        source = self.base / (uuid.uuid4().hex + ".package")
        source.write_bytes(payload)
        digest = self.module.sha256(source)
        return {"id": owner, "directory": str(self.directory), "archive_sha256": "a" * 64,
                "files": [{"source": str(source), "name": f"OpenSCP_{digest}.package", "sha256": digest}]}

    def test_replace_archives_old_and_preserves_other_files(self):
        first, second = self.plan(b"first"), self.plan(b"second")
        self.module.cmd_install_scmod(first)
        unrelated = self.directory / "another.package"
        unrelated.write_bytes(b"unrelated")
        self.module.cmd_install_scmod(second)
        self.assertFalse((self.directory / first["files"][0]["name"]).exists())
        self.assertEqual((self.directory / second["files"][0]["name"]).read_bytes(), b"second")
        self.assertEqual(unrelated.read_bytes(), b"unrelated")
        ledger = (self.base / "test-archive/MANIFEST.md").read_text(encoding="utf-8")
        self.assertIn("archived", ledger)
        self.assertIn(second["files"][0]["sha256"], ledger)

    def test_failed_deploy_rolls_back_packages_and_inventory(self):
        first, second = self.plan(b"first"), self.plan(b"second")
        self.module.cmd_install_scmod(first)
        real = self.module.append_manifest
        def fail_deploy(lines):
            if any("SCMOD deploy" in line for line in lines):
                raise OSError("injected ledger write failure")
            real(lines)
        with patch.object(self.module, "append_manifest", fail_deploy):
            with self.assertRaises(OSError):
                self.module.cmd_install_scmod(second)
        self.assertEqual((self.directory / first["files"][0]["name"]).read_bytes(), b"first")
        self.assertFalse((self.directory / second["files"][0]["name"]).exists())
        inventory = json.loads((self.directory / ".openscp-installations.json").read_text(encoding="utf-8"))
        self.assertEqual(inventory[first["id"]]["files"][0]["sha256"], first["files"][0]["sha256"])

    def test_modified_owned_package_is_preserved_and_blocks_update(self):
        first, second = self.plan(b"first"), self.plan(b"second")
        self.module.cmd_install_scmod(first)
        path = self.directory / first["files"][0]["name"]
        path.write_bytes(b"manual change")
        with self.assertRaises(ValueError):
            self.module.cmd_install_scmod(second)
        self.assertEqual(path.read_bytes(), b"manual change")

    def test_other_owner_collision_and_concurrent_lock_are_rejected(self):
        first = self.plan(b"first")
        self.module.cmd_install_scmod(first)
        other = self.plan(b"first", "org.example.other")
        with self.assertRaises(ValueError):
            self.module.cmd_install_scmod(other)
        lock = self.directory / ".openscp-install.lock"
        lock.write_text("other process")
        with self.assertRaises(FileExistsError):
            self.module.cmd_install_scmod(first)
        self.assertTrue(lock.exists())


if __name__ == "__main__":
    unittest.main()
