"""Exercise the pinned source mirror without a network or a Homebrew installation."""
import hashlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest import mock
import zipfile

import source


def digest(data):
    return hashlib.sha256(data).hexdigest()


class SourceMirrorTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.recipe = Path(tmp.name) / "fontconfig.rb"
        self.recipe.write_bytes(b"test recipe")
        self.folder = "fontconfig-2.18.4"
        self.member = self.folder + "/cached--fontconfig-2.18.4.tar.gz"
        mirror = io.BytesIO()
        with zipfile.ZipFile(mirror, "w") as z:
            z.writestr(self.member, b"pinned bytes")
            z.writestr("other/file", b"unrelated")
        self.output = zipfile.ZipFile(io.BytesIO(), "w")
        self.addCleanup(self.output.close)
        pins = mock.patch.multiple(source, FONTCONFIG_RECIPE=digest(self.recipe.read_bytes()),
                                   FONTCONFIG_SOURCE=digest(b"pinned bytes"),
                                   MIRROR_SHA256=digest(mirror.getvalue()))
        pins.start()
        self.addCleanup(pins.stop)
        fetch = mock.patch.object(source, "run", side_effect=lambda *args: args[-2].write_bytes(mirror.getvalue()))
        self.fetch = fetch.start()
        self.addCleanup(fetch.stop)

    def test_only_the_verified_source_is_copied(self):
        self.assertTrue(source.recover_fontconfig(self.folder, self.recipe, self.output))
        self.assertEqual(self.output.namelist(), [self.member])
        self.assertEqual(self.output.read(self.member), b"pinned bytes")

    def test_never_fetch_for_other_versions_or_recipes(self):
        self.assertFalse(source.recover_fontconfig("fontconfig-2.18.5", self.recipe, self.output))
        self.recipe.write_bytes(b"changed")
        self.assertFalse(source.recover_fontconfig(self.folder, self.recipe, self.output))
        self.fetch.assert_not_called()

    def test_both_checksums_are_required(self):
        for pin in ("MIRROR_SHA256", "FONTCONFIG_SOURCE"):
            with self.subTest(pin=pin), mock.patch.object(source, pin, "0" * 64):
                with self.assertRaises(SystemExit):
                    source.recover_fontconfig(self.folder, self.recipe, self.output)
                self.assertEqual(self.output.namelist(), [])
