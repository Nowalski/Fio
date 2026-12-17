"""Synthetic Mach-O/archive fixtures. No host tools, signing or network access."""
import hashlib
import json
import os
from pathlib import Path
import plistlib
import struct
import tempfile
import unittest

from audit_distribution import (ARCH, ASM, FRAMEWORKS, MACOS, MAGIC64, MPV, PLIST,
                                RECEIPT, RESOURCE_ROOT, audit, binary, local_link, unique)

EXE = MACOS + "FioPlayer"
GTK = FRAMEWORKS + "libgtk-3.0.dylib"
GLIB = FRAMEWORKS + "libglib-2.0.0.dylib"
PIXBUF = FRAMEWORKS + "pixbuf/libpixbufloader-svg.so"


def packed(cmd, ref, start):
    size = (start + len(ref) + 1 + 7) & ~7
    return (struct.pack("<III", cmd, size, start) + b"\0" * (start - 12) + ref.encode("ascii")
            + b"\0" * (size - start - len(ref)))


def macho(arch, role, name, loads=(), extra=b"", os=0x0f0000, subtype=None, platform=1,
          legacy=False):
    commands = [struct.pack("<4I", 0x24, 16, os, 0x0f0000)] if legacy else [
        struct.pack("<6I", 0x32, 24, platform, os, 0x0f0000, 0)]
    if role == 2:
        commands.append(packed(0xE, "/usr/lib/dyld", 12))
    if role == 6:
        commands.append(packed(0xD, "@rpath/" + name, 24))
    for cmd, ref in loads:
        commands.append(packed(cmd, ref, 24))
    if extra:
        commands.append(extra)
    span = b"".join(commands)
    cpu_sub = (0 if arch == "arm64" else 3) if subtype is None else subtype
    return ASM.pack(0xfeedfacf, ARCH[arch], cpu_sub, role, len(commands), len(span), 0, 0) + span


@unittest.skipUnless(os.name == "posix", "Auditor requires a faithful POSIX filesystem")
class AuditTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        root = Path(self.temp.name)
        self.app = root / "Staged Fio 0.1.6.app"
        self.sources = root / "source"
        self.sources.mkdir()
        self.lock = {"format": 1, "version": "0.1.6", "arch": "arm64", "minimum_macos": "15.0",
                     "sources": {}, "files": {}, "dynamic_roots": [MPV, PIXBUF]}
        self.info = {"CFBundlePackageType": "APPL", "CFBundleIdentifier": "io.github.nowalski.Fio",
                     "CFBundleShortVersionString": "0.1.6", "CFBundleVersion": "0.1.6",
                     "LSMinimumSystemVersion": "15.0", "CFBundleExecutable": "FioPlayer"}
        for project, license_id in (("fio", "GPL-3.0-or-later"), ("gtk", "LGPL-2.1-or-later"),
                                    ("mpv", "GPL-2.0-or-later"), ("glib", "LGPL-2.1-or-later"),
                                    ("librsvg", "LGPL-2.1-or-later")):
            records = []
            for suffix in ("source.tar.gz", "recipe.py", "LICENSE"):
                name = f"{project}-{suffix}"
                data = f"synthetic {name}".encode()
                (self.sources / name).write_bytes(data)
                records.append({"path": name, "sha256": hashlib.sha256(data).hexdigest()})
            self.lock["sources"][project] = {
                "version": "test", "license": license_id, "upstream": f"https://example.invalid/{project}",
                "archives": [records[0]], "recipe": records[1], "patches": [], "notices": [records[2]],
            }
        self.write(PLIST, plistlib.dumps(self.info), "fio")
        for name in ("LICENSE", "THIRD-PARTY-LICENSES.txt", "Fio.icns"):
            self.write(RESOURCE_ROOT + name, b"fixture", "fio")
        self.normal_binaries()
        self.write_receipt()

    def write_receipt(self, **changes):
        marker = {"schema": "fio-macos-runtime-closure-v1", "version": self.lock["version"],
                  "architecture": self.lock["arch"], "libmpv": MPV}
        marker.update(changes)
        self.write(RECEIPT, json.dumps(marker).encode(), "fio")

    def write(self, path, data, owner):
        p = self.app / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data)
        self.lock["files"][path] = {"sha256": hashlib.sha256(data).hexdigest(), "source": owner}

    def image(self, file, role, owner, loads=(), **opts):
        self.write(file, macho(opts.pop("arch", self.lock["arch"]), role, Path(file).name, loads,
                               **opts), owner)
        if role == 2:
            (self.app / file).chmod(0o755)

    def normal_binaries(self):
        self.image(EXE, 2, "fio", [(0xC, "@loader_path/../Frameworks/libgtk-3.0.dylib"),
                                  (0x80000018, "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit")])
        self.image(GTK, 6, "gtk", [(0x8000001F, "@loader_path/libglib-2.0.0.dylib")])
        self.image(GLIB, 6, "glib", [(0xC, "/usr/lib/libSystem.B.dylib")])
        self.image(MPV, 6, "mpv", [(0x80000023, "@loader_path/libglib-2.0.0.dylib")])
        self.image(PIXBUF, 8, "librsvg", [(0x20, "@loader_path/../libglib-2.0.0.dylib")])

    def verify(self):
        return audit(self.app, self.sources, self.lock)

    def test_exact_local_closure_resolves_under_a_path_with_spaces(self):
        self.assertEqual(self.verify()["images"], 5)
        self.assertEqual(self.verify()["status"], "static-only")
        self.assertTrue(self.verify()["requires_native_finder_test_signing_notarization_and_source_review"])

    def test_bottle_path_is_not_a_distribution_dependency(self):
        for path in ("/opt/homebrew/opt/lib/libglib-2.0.0.dylib", "@rpath/libglib-2.0.0.dylib",
                     "libglib-2.0.0.dylib", "/usr/local/lib/libmpv.2.dylib"):
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "Unrelocated"):
                self.image(GTK, 6, "gtk", [(0xC, path)])
                self.verify()

    def test_missing_and_wrong_type_recursive_dependencies_fail(self):
        for path in ("wrong.dylib", "pixbuf/libpixbufloader-svg.so"):
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "Missing or non-dylib"):
                self.image(GTK, 6, "gtk", [(0xC, "@loader_path/" + path)])
                self.verify()

    def test_no_runtime_search_environment_or_new_unscoped_code(self):
        for cmd in (0x8000001C, 0x27, 0x80000035):
            with self.subTest(cmd=cmd), self.assertRaisesRegex(ValueError, "Unsupported dylib search"):
                self.image(EXE, 2, "fio", extra=packed(cmd, "/opt/homebrew/lib", 12))
                self.verify()
        self.normal_binaries()
        self.info["LSEnvironment"] = {"XDG_DATA_DIRS": "/opt/homebrew/share"}
        self.write(PLIST, plistlib.dumps(self.info), "fio")
        with self.assertRaisesRegex(ValueError, "inject developer environment"):
            self.verify()

    def test_parent_paths_cannot_escape_even_if_system_directory_exists(self):
        with self.assertRaisesRegex(ValueError, "escapes"):
            local_link(EXE, "@loader_path/../../../usr/lib/libx.dylib")
        for path in ("/usr/lib/../local/libevil.dylib", "/System/Library/Frameworks/../../foo"):
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "Noncanonical"):
                local_link(EXE, path)

    def test_newer_os_in_one_dylib_cannot_pass_old_release_floor(self):
        self.image(MPV, 6, "mpv", os=0x1a0000)
        with self.assertRaisesRegex(ValueError, "needs newer macOS"):
            self.verify()

    def test_intel_profile_uses_same_version_but_not_mixed_arch(self):
        self.lock["arch"] = "x86_64"
        self.write_receipt()
        with self.assertRaisesRegex(ValueError, "Wrong Mach-O architecture"):
            self.verify()
        self.normal_binaries()
        self.assertEqual(self.verify()["arch"], "x86_64")
        self.assertEqual(self.verify()["version"], "0.1.6")

    def test_cpu_subtype_and_platform_are_strict(self):
        self.image(MPV, 6, "mpv", subtype=2)
        with self.assertRaisesRegex(ValueError, "subtype"):
            self.verify()
        self.image(MPV, 6, "mpv", platform=6)
        with self.assertRaisesRegex(ValueError, "platform"):
            self.verify()

    def test_old_mac_min_load_command_is_supported(self):
        self.image(MPV, 6, "mpv", legacy=True, os=0x0b0000)
        self.assertEqual(self.verify()["images"], 5)

    def test_mpvs_dynamic_load_is_never_inferred_from_lc_load(self):
        self.lock["dynamic_roots"].remove(MPV)
        with self.assertRaisesRegex(ValueError, "include bundled libmpv"):
            self.verify()
        self.lock["dynamic_roots"] = [MPV]
        with self.assertRaisesRegex(ValueError, "unreachable"):
            self.verify()

    def test_source_mismatch_and_no_license_archive_rejected(self):
        entry = self.lock["sources"]["mpv"]["archives"][0]
        (self.sources / entry["path"]).write_bytes(b"other source")
        with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
            self.verify()
        self.lock["sources"]["mpv"]["archives"].clear()
        with self.assertRaisesRegex(ValueError, "Missing mpv archives"):
            self.verify()

    def test_rogue_resource_symlink_case_collision_and_unlocked_file_fail(self):
        path = self.app / RESOURCE_ROOT / "unexpected"
        path.write_bytes(b"rogue file")
        with self.assertRaisesRegex(ValueError, "inventory differs"):
            self.verify()
        path.unlink()
        path = self.app / RESOURCE_ROOT / "fio.icns"
        if not path.exists():  # A default case-insensitive Mac volume prevents the duplicate.
            path.write_bytes(b"same name on default Mac file systems")
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                self.verify()
            path.unlink()
        (self.app / RESOURCE_ROOT / "external").symlink_to(self.sources)
        with self.assertRaisesRegex(ValueError, "Not a regular"):
            self.verify()

    def test_runtime_cache_cannot_depend_on_a_brew_prefix(self):
        self.write(RESOURCE_ROOT + "loaders.cache", b'"/opt/homebrew/opt/gdk-pixbuf/loader.so"', "gtk")
        with self.assertRaisesRegex(ValueError, "cache/config"):
            self.verify()

    def test_source_only_input_requires_an_explicit_reachable_owner(self):
        self.lock["sources"]["jinja2"] = dict(self.lock["sources"]["glib"])
        with self.assertRaisesRegex(ValueError, "Unused sources"):
            self.verify()
        self.lock["format"] = 2
        self.lock["build_inputs"] = {"mpv": ["jinja2"]}
        self.assertEqual(self.verify()["build_only_components"], ["jinja2"])
        self.lock["build_inputs"] = {"mpv": ["missing"]}
        with self.assertRaisesRegex(ValueError, "Invalid build input"):
            self.verify()

    def test_source_inventory_and_nonempty_shipped_notices(self):
        p = self.sources / "unlisted-trace.txt"
        p.write_text("diagnostic")
        with self.assertRaisesRegex(ValueError, "Source payload inventory"):
            self.verify()
        p.unlink()
        self.write(RESOURCE_ROOT + "THIRD-PARTY-LICENSES.txt", b"  ", "fio")
        with self.assertRaisesRegex(ValueError, "Missing shipped license notes"):
            self.verify()

    def test_real_loader_configs_reject_external_paths(self):
        cache = RESOURCE_ROOT + "lib/gdk-pixbuf-2.0/2.10.0/loaders.cache"
        self.write(cache, b'"/Users/runner/work/_temp/libtest.so"\n', "gtk")
        with self.assertRaisesRegex(ValueError, "absolute path"):
            self.verify()
        self.write(cache, b'"Frameworks/pixbuf/libpixbufloader-svg.so"\n', "gtk")
        self.assertEqual(self.verify()["status"], "static-only")
        settings = RESOURCE_ROOT + "etc/gtk-3.0/settings.ini"
        self.write(settings, b"[Settings]\ngtk-modules=/private/tmp/libtest.so\n", "gtk")
        with self.assertRaisesRegex(ValueError, "module path"):
            self.verify()

    def test_hashes_and_no_independent_platform_relabel(self):
        p = self.app / MPV
        p.write_bytes(p.read_bytes() + b"tampered")
        with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
            self.verify()
        self.normal_binaries()
        self.lock["version"] = "0.1.7"
        self.write_receipt()
        with self.assertRaisesRegex(ValueError, "plist and release lock disagree"):
            self.verify()

    def test_truncated_mach_o_and_universal_inputs_fail(self):
        p = self.app / EXE
        p.write_bytes(MAGIC64)
        with self.assertRaisesRegex(ValueError, "Truncated Mach-O"):
            binary(p, "arm64")
        p.write_bytes(b"\xca\xfe\xba\xbe")
        with self.assertRaisesRegex(ValueError, "thin native"):
            binary(p, "arm64")

    def test_release_receipt_requires_exact_profile_and_bundle_filename(self):
        for invalid in ({"schema": "v2"}, {"architecture": "x86_64"}, {"version": "0.1.4"},
                        {"libmpv": "@rpath/libmpv.2.dylib"}, {"unrecognized": "ignored"}):
            with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "receipt and release"):
                self.write_receipt(**invalid)
                self.verify()

    def test_actual_entry_must_have_execute_permission(self):
        (self.app / EXE).chmod(0o644)
        with self.assertRaisesRegex(ValueError, "not executable native code"):
            self.verify()

    def test_duplicate_json_fields_are_rejected(self):
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            json.loads('{"format":1,"format":1}', object_pairs_hook=unique)


if __name__ == "__main__":
    unittest.main()
