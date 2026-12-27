"""Simulate Apple tools. Never use a real certificate, keychain or notary service."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[2] / "packaging/notarize.sh"
IMAGE = "PatioCNC-test-macos.dmg"


class Notarization(unittest.TestCase):
    def simulate(self, **overrides):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / IMAGE).touch()
            stub = root / "stub"
            stub.write_text("""#!/bin/bash
echo "${0##*/} $1" >> calls
case "${0##*/} $1" in
  'security find-identity') echo '1) 0123456789012345678901234567890123456789 "Developer ID Application: Test"' ;;
  'plutil -extract')
    case "$2" in
      status) echo "$STATUS" ;;
      id) echo test-id ;;
      CFBundleShortVersionString) echo 1.0 ;;
    esac ;;
  'base64 -D') cat ;;
  'xcrun notarytool') echo '{"id": "test-id"}'; exit "${NOTARY_EXIT:-0}" ;;
esac
""")
            stub.chmod(0o700)
            for tool in "base64 security codesign ditto xcrun plutil spctl hdiutil openssl".split():
                (root / tool).symlink_to(stub)
            env = dict(PATH=f"{folder}:/usr/bin:/bin", RUNNER_TEMP=folder,
                       GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REF="refs/heads/main",
                       MAC_CERT_P12="fake", MAC_CERT_PASSWORD="fake", MAC_NOTARY_P8="fake",
                       MAC_KEY_ID="fake", MAC_ISSUER_ID="fake", STATUS="Accepted")
            env.update(overrides)
            result = subprocess.run(["bash", SCRIPT, IMAGE], cwd=root, env=env,
                                    capture_output=True, text=True)
            self.assertFalse(list(root.glob("patio-sign.*")))
            calls = root / "calls"
            self.output = result.stdout
            return result.returncode, calls.read_text() if calls.exists() else ""

    def test_ref_and_credential_checks_precede_keychain(self):
        for case in (dict(GITHUB_REF="refs/heads/topic"), dict(GITHUB_EVENT_NAME="push"),
                     dict(MAC_CERT_P12="")):
            code, calls = self.simulate(**case)
            self.assertNotEqual(code, 0)
            self.assertEqual(calls, "")

    def test_rejection_stops_before_stapling_and_cleans_up(self):
        code, calls = self.simulate(STATUS="Invalid")
        self.assertNotEqual(code, 0)
        self.assertNotIn("xcrun stapler", calls)
        self.assertTrue(calls.endswith("security delete-keychain\n"))

    def test_a_failed_submission_still_names_its_id(self):
        code, calls = self.simulate(NOTARY_EXIT="1")
        self.assertNotEqual(code, 0)
        self.assertIn("test-id", self.output)
        self.assertNotIn("xcrun stapler", calls)

    def test_two_submissions_and_cleanup(self):
        code, calls = self.simulate()
        self.assertEqual(code, 0)
        self.assertEqual(calls.count("xcrun notarytool"), 2)
        self.assertEqual(calls.count("xcrun stapler"), 4)
        self.assertTrue(calls.endswith("security delete-keychain\n"))
