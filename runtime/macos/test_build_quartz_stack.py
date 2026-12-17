"""Validate the Quartz build contract without claiming a native build."""
import hashlib
import io
import json
from pathlib import Path
import platform
import subprocess
import sys
import tarfile
import tempfile
import unittest

from build_media_spine import url_ok
from build_quartz_stack import DEFAULT_THROUGH, FULL_GTK, GTK_FOCUS, ORDER, PROXY, STAGE_OPTIONS, URLS
from build_quartz_stack import checked_features, focus_patches, records, stages


class QuartzTests(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.temp = Path(self.folder.name).resolve()

    def test_source_only_profiles_keep_auditable_stage_order(self):
        pins = records()
        self.assertEqual(len(pins), len(ORDER) + 1)
        self.assertEqual(ORDER[ORDER.index(DEFAULT_THROUGH) + 1:], FULL_GTK)
        self.assertLess(ORDER.index("libffi"), ORDER.index("glib"))
        self.assertLess(ORDER.index("glib"), ORDER.index("gdk-pixbuf"))
        self.assertLess(ORDER.index("libxml2"), ORDER.index("at-spi2-core"))
        self.assertLess(ORDER.index("dbus"), ORDER.index("at-spi2-core"))
        self.assertEqual(STAGE_OPTIONS["dbus"]["message_bus"], "false")
        self.assertEqual(STAGE_OPTIONS["at-spi2-core"]["atk_only"], "false")
        self.assertEqual(STAGE_OPTIONS["gtk+3"]["builtin_immodules"], "all")
        for row in pins.values():
            url_ok(row["url"], URLS)
        with self.assertRaisesRegex(ValueError, "unreviewed"):
            url_ok("https://dbus.freedesktop.org.example.com/a", URLS)
        # Source-tool allowlists for the existing media lane haven't expanded.
        with self.assertRaisesRegex(ValueError, "unreviewed"):
            url_ok(pins["dbus"]["url"])

    def archive(self, name, members):
        original = records()[name]
        archive = self.temp / original["archive"]
        with tarfile.open(archive, "w:xz") as t:
            for path, contents in members.items():
                info = tarfile.TarInfo("upstream/" + path)
                raw = contents.encode()
                info.size = len(raw)
                t.addfile(info, io.BytesIO(raw))
        row = dict(original, sha256=hashlib.sha256(archive.read_bytes()).hexdigest())
        return {name: row}

    def test_autoconf_requires_real_declared_options(self):
        row = self.archive("libpng", {"LICENSE": "text", "configure": "--disable-tests\n"})
        with self.assertRaisesRegex(ValueError, "no option --disable-tools"):
            stages(row, self.temp, ["libpng"])
        row = self.archive("libpng", {"LICENSE": "text", "configure": "--disable-tests --disable-tools"})
        self.assertEqual(stages(row, self.temp, ["libpng"])["libpng"]["autoconf"],
                         ["--disable-tests", "--disable-tools"])
        row = self.archive("libxml2", {"Copyright": "text", "configure": "--with-python --with-icu"})
        with self.assertRaisesRegex(ValueError, "no option --without-http"):
            stages(row, self.temp, ["libxml2"])

    def test_glib_preflight_checks_static_gvdb_and_exact_proxy_checksum(self):
        needed = dict(records()["glib"]["meson_options"], **STAGE_OPTIONS["glib"])
        types = {"tests": "boolean", "documentation": "boolean", "file_monitor_backend": "string"}
        options = "\n".join(f"option('{name}', type: '{types.get(name, 'feature')}')" for name in needed)
        contents = {
            "LICENSES/LGPL-2.1-or-later.txt": "text",
            "meson.options": options,
            "subprojects/proxy-libintl.wrap": f"source_filename = {PROXY['archive']}\nsource_hash = {'0'*64}\n",
        }
        with self.assertRaisesRegex(ValueError, "wrap differs"):
            stages(self.archive("glib", contents), self.temp, ["glib"])
        contents["subprojects/proxy-libintl.wrap"] = contents["subprojects/proxy-libintl.wrap"].replace("0"*64, PROXY["sha256"])
        with self.assertRaisesRegex(ValueError, "GVDB"):
            stages(self.archive("glib", contents), self.temp, ["glib"])
        contents.update({"subprojects/gvdb/meson.build": "fixture",
                         "subprojects/gvdb/LICENSES/LGPL-2.1-or-later.txt": "fixture"})
        self.assertEqual(stages(self.archive("glib", contents), self.temp, ["glib"])["glib"]["meson"], needed)

    def test_requires_exact_upstream_focus_patches(self):
        self.assertEqual(set(GTK_FOCUS), {"gtk3-focus-open", "gtk3-focus-close"})
        with self.assertRaisesRegex(ValueError, "Missing/invalid source"):
            focus_patches(self.temp)
        first = next(iter(GTK_FOCUS.values()))
        (self.temp / first["archive"]).write_text("unverified patch")
        with self.assertRaisesRegex(ValueError, "SHA-256 differs"):
            focus_patches(self.temp)

    def test_checked_configuration_not_just_requested_flags(self):
        (self.temp / "src").mkdir()
        cairo = self.temp / "src/cairo-features.h"
        cairo.write_text("#define CAIRO_HAS_QUARTZ_SURFACE 1\n#define CAIRO_HAS_PNG_FUNCTIONS 1\n")
        with self.assertRaisesRegex(ValueError, "CAIRO_HAS_QUARTZ_FONT"):
            checked_features("cairo", self.temp)
        cairo.write_text(cairo.read_text() + "#define CAIRO_HAS_QUARTZ_FONT 1\n")
        checked_features("cairo", self.temp)
        (self.temp / "config.h").write_text("#define HAVE_CORE_TEXT 0\n")
        with self.assertRaisesRegex(ValueError, "HAVE_CORE_TEXT"):
            checked_features("pango", self.temp)
        (self.temp / "config.h").write_text("#define HAVE_CORE_TEXT 1\n")
        checked_features("pango", self.temp)

    def test_cli_plan_never_claims_artifact(self):
        tool = Path(__file__).with_name("build_quartz_stack.py")
        result = json.loads(subprocess.check_output([sys.executable, "-B", str(tool), "plan"], text=True))
        self.assertEqual(result["status"], "planning-only")
        self.assertEqual(result["default_end"], "libepoxy")
        self.assertEqual(result["native_build_order"][-1], "gtk+3")
        self.assertEqual(len(result["sources"]), len(ORDER) + 1)

    @unittest.skipIf(platform.system() == "Darwin" and platform.machine() == "arm64",
                     "Non-native guard only")
    def test_non_native_cli_rejects_before_writing(self):
        tool = Path(__file__).with_name("build_quartz_stack.py")
        result = subprocess.run([sys.executable, "-B", str(tool), "build", "--archives", str(self.temp),
                                 "--work", str(self.temp / "work"), "--xcode-build", "UNKNOWN",
                                 "--through", "gtk+3"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("requires an Apple Silicon macOS host", result.stderr)
        self.assertFalse((self.temp / "work").exists())


if __name__ == "__main__":
    unittest.main()
