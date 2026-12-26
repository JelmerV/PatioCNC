import unittest

from check_macos import check_target


class DeploymentTargets(unittest.TestCase):
    def test_build_version_ignores_newer_sdk(self):
        commands = """Load command 9
      cmd LC_BUILD_VERSION
  cmdsize 32
 platform 1
    minos 11.0.0
      sdk 15.1
"""
        self.assertEqual(check_target("arm64", commands, "11.0"), "11.0.0")

    def test_legacy_intel_target(self):
        commands = "Load command 2\n cmd LC_VERSION_MIN_MACOSX\n version 10.13\n"
        self.assertEqual(check_target("x86_64", commands, "11.0"), "10.13")

    def test_rejects_newer_patch_release(self):
        with self.assertRaisesRegex(ValueError, "arm64 requires macOS 11.0.1"):
            check_target("arm64", "cmd LC_BUILD_VERSION\n minos 11.0.1", "11.0")

    def test_unrelated_versions_cannot_supply_a_missing_target(self):
        with self.assertRaisesRegex(ValueError, "No macOS deployment target"):
            check_target("x86_64", "cmd LC_UUID\n version 10.9", "11.0")
