import json
import unittest

from jpegxl_record import DISABLED, ENABLED, PROFILE, SCHEMA, VERSION_KEYS, generate

class RecordTests(unittest.TestCase):
    def setUp(self):
        self.profile = {**PROFILE,
                        **{k: "ON" for k in ENABLED},
                        **{k: "OFF" for k in DISABLED},
                        **dict(zip(VERSION_KEYS, ["3", "31", "6"])),
                        "JPEGXL_ENABLE_HWY_AVX2": "true"}
        self.c = 'set(CMAKE_C_COMPILER_ID "GNU")\nset(CMAKE_C_COMPILER_VERSION "14.2.0")'
        self.cxx = self.c.replace("CMAKE_C_", "CMAKE_CXX_")
    def cache(self):
        return "\n".join(f"{k}:{'BOOL' if k.endswith('AVX2') else 'STRING'}={v}"
                         for k, v in self.profile.items())
    def test_records_effective_flags_without_host_paths(self):
        stable = generate(self.cache(), self.c, self.cxx)
        noisy = generate(self.cache() + "\nCMAKE_PWD:PATH=/home/user/private", self.c, self.cxx)
        self.assertEqual(stable, noisy)
        self.assertNotIn("/work/", json.dumps(stable))
        self.assertNotIn("/usr/bin", json.dumps(stable))
        self.assertEqual(stable["schema"], SCHEMA)
        self.assertTrue(stable["switches"]["JPEGXL_ENABLE_HWY_AVX2"])
        self.assertEqual(stable["compilers"]["cxx"]["version"], "14.2.0")
    def test_missing_or_reconfigured_switch_blocks(self):
        self.profile["PROVISION_DEPENDENCIES"] = "ON"
        with self.assertRaisesRegex(ValueError, "PROVISION_DEPENDENCIES"):
            generate(self.cache(), self.c, self.cxx)
        self.profile.pop("PROVISION_DEPENDENCIES")
        with self.assertRaisesRegex(ValueError, "PROVISION_DEPENDENCIES"):
            generate(self.cache(), self.c, self.cxx)
    def test_changed_target_or_noncanonical_color_dependency_blocks(self):
        self.profile["CMAKE_SYSTEM_NAME"] = "Host"
        with self.assertRaisesRegex(ValueError, "CMAKE_SYSTEM_NAME"):
            generate(self.cache(), self.c, self.cxx)
        self.profile["CMAKE_SYSTEM_NAME"] = "Windows"
        self.profile["JPEGXL_ENABLE_SKCMS"] = "OFF"
        with self.assertRaisesRegex(ValueError, "JPEGXL_ENABLE_SKCMS"):
            generate(self.cache(), self.c, self.cxx)
    def test_duplicate_metadata_and_absent_compiler_fail_closed(self):
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            generate(self.cache() + "\nBUILD_TESTING:BOOL=ON", self.c, self.cxx)
        with self.assertRaisesRegex(ValueError, "VERSION"):
            generate(self.cache(), self.c, self.cxx.splitlines()[0])

if __name__ == "__main__":
    unittest.main()
