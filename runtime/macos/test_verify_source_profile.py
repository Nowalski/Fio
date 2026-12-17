"""Component option and closure negatives; uses only temporary source fixtures."""
import io
import hashlib
import tarfile
import tempfile
from pathlib import Path
import unittest

from verify_source_profile import ffmpeg_flags, meson_flags, required_record, unique, verify


FLAGS = ("option('pan', type: 'boolean', value: true)\n"
         "option('gtk', type: 'feature', value: 'auto')\n"
         "option('backend', type: 'combo', choices: ['quartz', 'x11'])\n"
         "option('loaders', type: 'array', choices: ['png', 'jpeg'])\n"
         "option('version-arg', type: 'string', value: '')")
CONFIGURE = "TMP=1\n--disable-autodetect\n--disable-nonfree\nsecuretransport\n--arch=ARCH\n"
SAMPLE_OPTIONS = ["--disable-autodetect","--disable-nonfree","--enable-securetransport","--arch=aarch64"]


class OptionChecks(unittest.TestCase):
    def test_exact_source_option_families(self):
        options={"pan":"false","gtk":"enabled","backend":"quartz","loaders":"png,jpeg",
                 "version-arg":"/tmp/isolated"}
        self.assertEqual(meson_flags(FLAGS,options),5)
        for bad in ({"doesnotexist":"false"},{"pan":"enabled"},{"loaders":"svg"},{"backend":"wayland"}):
            with self.subTest(options=bad), self.assertRaises(ValueError):
                meson_flags(FLAGS,bad)

    def test_catch_duplicate_gate_and_required_tls_selection(self):
        self.assertEqual(ffmpeg_flags(CONFIGURE,SAMPLE_OPTIONS),4)
        for bad in (["--arch=x86_64"], ["--unavailable"], ["--prefix"], [""]):
            with self.subTest(flags=bad), self.assertRaises(ValueError):
                ffmpeg_flags(CONFIGURE,SAMPLE_OPTIONS+bad)
        with self.assertRaisesRegex(ValueError, "platform TLS"):
            ffmpeg_flags(CONFIGURE,SAMPLE_OPTIONS[:2])

    def test_source_record_no_absolute_or_credentialed_url_path(self):
        base={"name":"gtk+3","version":"3.24.52","role":"core-source","archive":"gtk-3.24.52.tar.xz",
              "url":"https://example.invalid/gtk.tar.xz","sha256":"5"*64,"digest_reference":"upstream",
              "notice_candidates":["LICENSE"],"meson_options":{}}
        self.assertEqual(required_record(base),"gtk+3")
        for bad in ({"url":"https://u:p@example.invalid/file"},{"archive":"../gtk.tar.xz"},
                    {"sha256":"gone"},{"role":"ready-for-release"}):
            with self.subTest(record=bad), self.assertRaises(ValueError):
                required_record(dict(base,**bad))
        with self.assertRaisesRegex(ValueError,"Duplicate"):
            unique([("schema",2),("schema",2)])

    def test_byte_mismatch_blocks_before_trusting_archive(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d); p=root/"source.tar.gz"
            with tarfile.open(p,"w:gz") as pack:
                data=b"made-up synthetic license"
                member=tarfile.TarInfo("project/LICENSE")
                member.size=len(data)
                pack.addfile(member,io.BytesIO(data))
            unit={"name":"gtk+3","version":"3.24.52","role":"core-source","archive":p.name,
                  "url":"https://example.invalid/gtk.tar.xz","sha256":"7"*64,
                  "digest_reference":"upstream","notice_candidates":["LICENSE"],"meson_options":{}}
            profile={"schema":"fio-macos-arm64-source-candidates-v1","state":"planning-only-no-native-build",
                     "architecture":"arm64","os_target":"15.0","components":[unit]}
            with self.assertRaisesRegex(ValueError,"Wrong source bytes"):
                verify(profile,root)
            unit["sha256"]=hashlib.sha256(p.read_bytes()).hexdigest()
            unit["notice_candidates"]=["MISSING"]
            with self.assertRaisesRegex(ValueError,"review actual upstream notice"):
                verify(profile,root)


if __name__=="__main__":
    unittest.main()
