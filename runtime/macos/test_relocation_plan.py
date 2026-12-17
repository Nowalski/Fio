"""Source-only deterministic checks; no Mac, binaries or signing required."""
import hashlib
from pathlib import Path
import struct
import tempfile
import unittest

from relocation_plan import ENGINE, MAIN, MH_BUNDLE, MH_DYLIB, MH_EXECUTE, macho, plan

PREFIX = "/tmp/fio-native-arm64/prefix"
GLIB = "Contents/Frameworks/libglib-2.0.0.dylib"
GTK = "Contents/Frameworks/libgtk-3.0.dylib"
SVG = "Contents/Frameworks/pixbuf/pixbuf-svg.so"


def record(cmd, name, start=24):
    raw = name.encode() + b"\0"
    total = (len(raw) + start + 7) & ~7
    return struct.pack("<III", cmd, total, start) + bytes(start - 12) + raw + bytes(total-start-len(raw))


def object_bytes(role, identity=None, imports=(), routes=(), platform=1, baseline=0xf0000):
    cmds = [struct.pack("<6I", 0x32, 24, platform, baseline, 0xf0000, 0)]
    if identity:
        cmds += [record(0xD, identity)]
    cmds += [record(kind, loc) for kind, loc in imports]
    cmds += [record(0x8000001C, loc, 12) for loc in routes]
    body = b"".join(cmds)
    return struct.pack("<8I", 0xfeedfacf, 0x0100000C, 0, role, len(cmds), len(body), 0, 0) + body


class PlanTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name) / "Fio local candidate.app"
        self.src_gtk = PREFIX + "/lib/libgtk-3.0.dylib"
        self.src_glib = PREFIX + "/lib/libglib-2.0.0.dylib"
        self.put(MAIN, MH_EXECUTE, imports=((0xC, self.src_gtk), (0xC, "/usr/lib/libSystem.B.dylib")),
                 routes=(PREFIX + "/lib",))
        self.put(GTK, MH_DYLIB, self.src_gtk, ((0x80000018, self.src_glib),))
        self.put(GLIB, MH_DYLIB, self.src_glib)
        self.put(ENGINE, MH_DYLIB, PREFIX + "/lib/libmpv.2.dylib",
                 ((0x8000001F, "@loader_path/libglib-2.0.0.dylib"),))

    def put(self, filename, *args, **kwargs):
        p = self.root / filename
        p.parent.mkdir(exist_ok=True, parents=True)
        p.write_bytes(object_bytes(*args, **kwargs))
        return p

    def test_plan_is_read_only_and_rewrites_good_paths(self):
        before = (self.root / MAIN).read_bytes()
        report = plan(self.root, PREFIX)
        parts = {r["image"]: r for r in report["plan"]}
        self.assertEqual(parts[MAIN]["changes"], {self.src_gtk: "@loader_path/../Frameworks/libgtk-3.0.dylib"})
        self.assertEqual(parts[MAIN]["remove_rpaths"], [PREFIX + "/lib"])
        self.assertEqual(parts[MAIN]["sha256_before"], hashlib.sha256(before).hexdigest())
        self.assertEqual(parts[GTK]["changes"][self.src_glib], "@loader_path/libglib-2.0.0.dylib")
        self.assertEqual(parts[GTK]["id"], "@rpath/libgtk-3.0.dylib")
        self.assertEqual(parts[ENGINE]["changes"], {})
        self.assertEqual(before, (self.root / MAIN).read_bytes())
        self.assertEqual(report["status"], "read-only-plan-not-applied")

    def test_requires_explicit_module_and_api_paths(self):
        self.put(SVG, MH_BUNDLE, imports=((0xC, self.src_glib),))
        with self.assertRaisesRegex(ValueError, "not listed"):
            plan(self.root, PREFIX)
        rep = plan(self.root, PREFIX, [SVG])
        loader = next(row for row in rep["plan"] if row["image"] == SVG)
        self.assertEqual(loader["changes"][self.src_glib], "@loader_path/../libglib-2.0.0.dylib")
        (self.root / ENGINE).unlink()
        with self.assertRaisesRegex(ValueError, "dlopened libmpv"):
            plan(self.root, PREFIX, [SVG])

    def test_does_not_guess_a_homonymous_dependency(self):
        for link in ("/opt/homebrew/lib/libglib-2.0.0.dylib",
                     "@rpath/libglib-2.0.0.dylib", "/usr/local/lib/libglib-2.0.0.dylib"):
            with self.subTest(link=link):
                self.put(GTK, MH_DYLIB, self.src_gtk, ((0xC, link),))
                with self.assertRaisesRegex(ValueError, "Unresolved dependency"):
                    plan(self.root, PREFIX)
        self.put(GTK, MH_DYLIB, self.src_gtk, ((0xC, "@rpath/libglib-2.0.0.dylib"),))
        self.put(GLIB, MH_DYLIB, "@rpath/libglib-2.0.0.dylib")
        self.assertEqual(len(plan(self.root, PREFIX)["plan"]), 4)

    def test_rejects_an_external_system_lookalike_and_escape(self):
        for link, msg in (("/usr/lib/../tmp/libpayload.dylib", "Noncanonical"),
                         ("@loader_path/../../outside.dylib", "leaves Frameworks")):
            with self.subTest(link=link):
                self.put(GTK, MH_DYLIB, self.src_gtk, ((0xC, link),))
                with self.assertRaisesRegex(ValueError, msg):
                    plan(self.root, PREFIX)

    def test_unknown_or_wrong_arch_is_not_accepted(self):
        for invalid in (b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\xcf\xfa\xed\xfe" + bytes(28)):
            (self.root / ENGINE).write_bytes(invalid)
            with self.assertRaises(ValueError):
                plan(self.root, PREFIX)
        self.put(ENGINE, MH_DYLIB, PREFIX + "/lib/libmpv.2.dylib", platform=6)
        with self.assertRaisesRegex(ValueError, "Not target macOS"):
            macho(self.root / ENGINE)

    def test_captures_maximum_minimum_os(self):
        self.put(ENGINE, MH_DYLIB, PREFIX + "/lib/libmpv.2.dylib", baseline=0x1a0000)
        self.assertEqual(plan(self.root, PREFIX)["minimum_macos"], "26.0.0")

    def test_forbids_live_prefix_symlink_duplicate_and_unrelated_code(self):
        with self.assertRaisesRegex(ValueError, "isolated build prefix"):
            plan(self.root, "/opt/homebrew")
        other = "Contents/Frameworks/extra.dylib"
        self.put(other, MH_DYLIB, self.src_glib)
        with self.assertRaisesRegex(ValueError, "Ambiguous"):
            plan(self.root, PREFIX)
        (self.root / other).unlink()
        (self.root / other).symlink_to(GLIB)
        with self.assertRaisesRegex(ValueError, "Symlink"):
            plan(self.root, PREFIX)


if __name__ == "__main__":
    unittest.main()
