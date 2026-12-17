"""Pure packaging tests; no compiler, package tools, or network are required."""
import gzip
import hashlib
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "build_linux_release", Path(__file__).with_name("build-linux-release.py")
)
build = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(build)

COMMIT = "e" * 40
IDENTITY = f"rustc 1.91.1\ncommit-hash: {COMMIT}\nrelease: 1.91.1"
OFFICIAL_HTML = b"<html><head></head><body>Apache License. Permission is hereby granted.</body></html>"


class TestRustLibraryNotices(unittest.TestCase):
    def setUp(self):
        self.workspace = tempfile.TemporaryDirectory()
        self.addCleanup(self.workspace.cleanup)
        self.root = Path(self.workspace.name)
        self.notice = self.root / "share/doc/rust/COPYRIGHT-library.html"
        self.notice.parent.mkdir(parents=True)

    def inputs(self, identity=IDENTITY):
        with (
            patch.dict(os.environ, {"RUSTC": "selected-rustc"}, clear=True),
            patch.object(build.shutil, "which", return_value="resolved-rustc"),
            patch.object(build, "output", side_effect=[identity, str(self.root)]) as command,
        ):
            result = build.rust_library_inputs()
            self.assertEqual([c.args for c in command.call_args_list],
                             [("resolved-rustc", "-vV"),
                              ("resolved-rustc", "--print", "sysroot")])
            return result

    def test_exact_notice_and_compiler_are_preserved(self):
        self.notice.write_bytes(OFFICIAL_HTML)
        env, identity, commit, contents = self.inputs()
        self.assertEqual((env["RUSTC"], identity, commit, contents),
                         ("resolved-rustc", IDENTITY, COMMIT, OFFICIAL_HTML))
        build.stage_rust_library_notices(self.root, identity, contents)
        notice = self.root / build.RUST_LIBRARY_NOTICE
        packed = notice.read_bytes()
        self.assertEqual(gzip.decompress(packed), OFFICIAL_HTML)
        self.assertEqual(packed[4:8], b"\0" * 4, "gzip timestamp must be deterministic")
        self.assertIn(hashlib.sha256(OFFICIAL_HTML).hexdigest(),
                      (self.root / build.RUST_LIBRARY_ORIGIN).read_text())
        build.stage_rust_library_notices(self.root, identity, contents)
        self.assertEqual(notice.read_bytes(), packed)

    def test_missing_notice_fails_closed(self):
        with self.assertRaisesRegex(SystemExit, "copyright notice is missing"):
            self.inputs()

    def test_truncated_notice_fails_closed(self):
        self.notice.write_bytes(b"<html><body>Apache License")
        with self.assertRaisesRegex(SystemExit, "notice is incomplete"):
            self.inputs()

    def test_unknown_compiler_fails_closed(self):
        with self.assertRaisesRegex(SystemExit, "verifiable source identity"):
            self.inputs("rustc custom builder")

    def test_native_elf_std_commit_matches_compiler(self):
        binary = self.root / "fio-player"
        good = f"\0/rustc/{COMMIT}/library/std/src/io/mod.rs\0".encode()
        binary.write_bytes(b"\x7fELF" + good)
        build.verify_rust_library_identity(binary, COMMIT)
        for payload in (b"\x7fELF no std fingerprint",
                        b"\x7fELF" + f"/rustc/{'a' * 40}/library/core/".encode(),
                        good + f"/rustc/{'0' * 40}/library/alloc/".encode()):
            with self.subTest(payload=payload):
                binary.write_bytes(payload)
                with self.assertRaisesRegex(SystemExit, "identity does not match"):
                    build.verify_rust_library_identity(binary, COMMIT)

    def test_readable_package_copyright_points_to_both_files(self):
        notices = build.notices({"packages": []})
        self.assertIn(build.RUST_LIBRARY_NOTICE, notices)
        self.assertIn(build.RUST_LIBRARY_ORIGIN, notices)


if __name__ == "__main__":
    unittest.main()
