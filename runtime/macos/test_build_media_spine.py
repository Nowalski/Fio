"""Host-only checks of the macOS build spine contract, never native playback."""
import hashlib
import io
from pathlib import Path
import platform
import subprocess
import sys
import tarfile
import tempfile
import unittest

from build_media_spine import (DEPLOYMENT, ORDER, describe_libs, dylib_names, hashed,
                              inspected_archive, profile, safe_dir, url_ok)
from test_relocation_plan import object_bytes
from relocation_plan import MH_DYLIB


class SpineTests(unittest.TestCase):
    def setUp(self):
        self.working = tempfile.TemporaryDirectory()
        self.addCleanup(self.working.cleanup)
        self.temp = Path(self.working.name).resolve()

    def test_core_pin_selection_and_guards(self):
        meta, components = profile()
        self.assertEqual(meta["os_target"], DEPLOYMENT)
        self.assertEqual(tuple(name for name in ORDER if name in components), ORDER)
        self.assertEqual(components["mpv"]["version"], "0.42.0")
        self.assertEqual(len({x["sha256"] for x in components.values()}), len(ORDER))
        for bad in ("http://ffmpeg.org/a", "https://unknown.invalid/a", "https://u@ffmpeg.org/a",
                    "https://ffmpeg.org:8443/a", "file:///tmp/test"):
            with self.subTest(url=bad), self.assertRaisesRegex(ValueError, "unreviewed"):
                url_ok(bad)

    def test_archive_bytes_not_optional(self):
        path=self.temp/"archive.tar.gz"
        path.write_bytes(b"example expected bytes")
        ok=hashlib.sha256(path.read_bytes()).hexdigest()
        self.assertEqual(hashed(self.temp,{"archive":path.name,"sha256":ok}),path)
        with self.assertRaisesRegex(ValueError,"differs"):
            hashed(self.temp,{"archive":path.name,"sha256":"0"*64})
        (self.temp/"symlink.tar.gz").symlink_to(path)
        with self.assertRaisesRegex(ValueError,"Missing/invalid"):
            hashed(self.temp,{"archive":"symlink.tar.gz","sha256":ok})

    def test_archive_manifest_validated_before_extraction(self):
        for names, pattern in [(("foo/file","foo/FIlE"), "Case alias"),
                               (("foo/file","else/file"), "Unexpected source archive roots"),
                               (("foo/../outside",), "Unexpected source path"),
                               (("foo/file",), None)]:
            data=io.BytesIO()
            with tarfile.open(fileobj=data,mode="w") as t:
                for name in names:
                    rec=tarfile.TarInfo(name)
                    rec.size=1
                    t.addfile(rec,io.BytesIO(b"x"))
            data.seek(0)
            with tarfile.open(fileobj=data) as parsed:
                if pattern:
                    with self.assertRaisesRegex(ValueError,pattern):
                        inspected_archive(parsed)
                else:
                    self.assertEqual(inspected_archive(parsed)[0],"foo")

    def test_wrong_or_nonfresh_build_stage_is_rejected(self):
        for invalid in (Path("."),Path("/"),Path("/opt/homebrew/a"),Path("/usr/local/a")):
            with self.subTest(path=invalid), self.assertRaises(ValueError):
                safe_dir(invalid)
        self.assertEqual(safe_dir(self.temp/"work",fresh=True),self.temp/"work")
        with self.assertRaises(FileExistsError):
            safe_dir(self.temp/"work",fresh=True)
        (self.temp/"alias").symlink_to(self.temp/"work",target_is_directory=True)
        with self.assertRaisesRegex(ValueError,"symlink"):
            safe_dir(self.temp/"alias")

    def library(self, filename, refs=(), rpaths=(), baseline=0x0F0000):
        p=self.temp/"lib"/filename
        p.parent.mkdir(exist_ok=True)
        p.write_bytes(object_bytes(MH_DYLIB,"@rpath/"+filename,refs,rpaths,baseline=baseline))
        return p

    def test_native_closure_preserves_source_ownership(self):
        a=self.library("libavcodec.63.0.dylib",[(0xC,"/usr/lib/libSystem.B.dylib")])
        (a.parent/"libavcodec.63.dylib").symlink_to(a.name)
        b=self.library("libmpv.2.0.dylib",[(0x80000018,"@rpath/libavcodec.63.dylib")],
                       (str(a.parent),))
        owners={a.name:"ffmpeg",b.name:"mpv"}
        published=describe_libs(self.temp,owners,dylib_names(self.temp))
        self.assertEqual(len(published),2)
        self.assertEqual(published[1]["imports"],[{"local":a.name,"source":"ffmpeg"}])
        self.assertNotIn(str(self.temp),str(published))

    def test_reject_host_libraries_search_paths_and_new_os_floor(self):
        for refs, rpaths, os, msg in [([(0xC,"/opt/homebrew/lib/libx.dylib")],(),0x0F0000,"Foreign dependency"),
                                      ([],("/usr/local/lib",),0x0F0000,"Foreign search path"),
                                      ([],(),0x1A0000,"deployment floor")]:
            p=self.library("libmpv.2.dylib",refs,rpaths,os)
            with self.subTest(refs=refs,rpaths=rpaths), self.assertRaisesRegex(ValueError,msg):
                describe_libs(self.temp,{p.name:"mpv"},dylib_names(self.temp))

    @unittest.skipIf(platform.system()=="Darwin" and platform.machine()=="arm64",
                     "Do not try to configure native tools from this host-only test")
    def test_nonmac_build_never_creates_stage(self):
        script=Path(__file__).with_name("build_media_spine.py")
        proc=subprocess.run([sys.executable,"-B",str(script),"build","--archives",str(self.temp),
                             "--work",str(self.temp/"not-created"),"--xcode-build","UNKNOWN"],
                             stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,check=False)
        self.assertEqual(proc.returncode,1)
        self.assertIn("requires an Apple Silicon macOS host",proc.stderr)
        self.assertFalse((self.temp/"not-created").exists())


if __name__=="__main__":
    unittest.main()
