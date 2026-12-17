"""Build-tool source staging tests; actual shaders use the check-generators CLI."""
import hashlib
import io
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

from build_media_spine import GENERATOR_SOURCES, generator_package, stage_generators, url_ok


class GeneratorStagingTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.temp = Path(temp.name)
        self.stage = self.temp / "placebo"
        for row in GENERATOR_SOURCES.values():
            (self.stage / "3rdparty" / row["vendor_dir"]).mkdir(parents=True)

    def make_archive(self, name, *, extra=(), omit=()):
        info = GENERATOR_SOURCES[name]
        path = self.temp / info["archive"]
        base = f"{name}-{info['version']}"
        with tarfile.open(path, "w:gz") as tar:
            entries = [("LICENSE.txt", b"license"), (f"src/{name}/__init__.py", b"# package")]
            if name == "markupsafe":
                entries.append((f"src/{name}/_native.py", b"# Python fallback"))
            entries += [(f"src/{name}/_speedups.c", b"not copied"),
                        ("setup.py", b"raise SystemExit('never execute setup code')")]
            entries += list(extra)
            for fn, content in entries:
                if fn not in omit:
                    member = tarfile.TarInfo(f"{base}/{fn}")
                    member.size = len(content)
                    tar.addfile(member, io.BytesIO(content))
        return {**info, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}

    def test_require_validated_sources_and_frozen_host(self):
        for name, row in GENERATOR_SOURCES.items():
            self.assertEqual(len(row["sha256"]), 64)
            url_ok(row["url"])
            self.make_archive(name)
            with self.assertRaisesRegex(ValueError, "SHA-256 differs"):
                generator_package(self.temp, name, row)
        with self.assertRaisesRegex(ValueError, "unreviewed"):
            url_ok("https://files.pythonhosted.org.example.invalid/fake.py")

    def test_stage_only_pure_python_into_upstream_folders(self):
        rows = {name: self.make_archive(name) for name in GENERATOR_SOURCES}
        with patch("build_media_spine.GENERATOR_SOURCES", rows):
            stage_generators(self.temp, self.stage)
            with self.assertRaisesRegex(ValueError, "unpopulated"):
                stage_generators(self.temp, self.stage)
        found = [p.relative_to(self.stage).as_posix() for p in self.stage.rglob("*") if p.is_file()]
        self.assertEqual(sorted(found), [
            "3rdparty/jinja/src/jinja2/__init__.py",
            "3rdparty/markupsafe/src/markupsafe/__init__.py",
            "3rdparty/markupsafe/src/markupsafe/_native.py",
        ])

    def test_refuse_incomplete_and_ambiguous_packages(self):
        missing = self.make_archive("markupsafe", omit=("src/markupsafe/_native.py",))
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            generator_package(self.temp, "markupsafe", missing)
        duplicate = self.make_archive("jinja2", extra=(("src/jinja2/__INIT__.py", b"other"),))
        with self.assertRaisesRegex(ValueError, "Case alias"):
            generator_package(self.temp, "jinja2", duplicate)
