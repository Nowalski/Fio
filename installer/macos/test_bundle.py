"""Host-independent bundle integrity checks. These do not claim Mac playback."""
import plistlib
import struct
import unittest
import zlib

from bundle import bundle_info, png, validate_probe, validate_draws


class BundleTest(unittest.TestCase):
    def setUp(self):
        self.data = {"FIO_BUILD_VERSION": "0.8.4", "FIO_MAC_BUNDLE_BUILD": "0.8.4",
                     "FIO_MAC_BREW": "/opt/homebrew"}

    def test_version_is_the_cargo_version(self):
        info = plistlib.loads(plistlib.dumps(bundle_info("0.8.4", self.data)))
        self.assertEqual(info["CFBundleShortVersionString"], "0.8.4")
        self.assertEqual(info["CFBundleVersion"], "0.8.4")
        self.assertEqual(info["FioBuildVersion"], "0.8.4")
        with self.assertRaises(ValueError):
            bundle_info("0.8.5", self.data)

    def test_nightly_does_not_collide(self):
        stable = bundle_info("0.8.4", self.data)
        night = bundle_info("0.8.4", dict(self.data, FIO_BUILD_VERSION="0.8.4-nightly.2",
                                           FIO_MAC_BUNDLE_BUILD="0.8.1026"))
        self.assertEqual(night["CFBundleShortVersionString"], "0.8.4")
        self.assertEqual(night["CFBundleVersion"], "0.8.1026")
        self.assertNotEqual(night["CFBundleIdentifier"], stable["CFBundleIdentifier"])

    def test_finder_can_offer_every_format_the_player_opens(self):
        broad, exact = bundle_info("0.8.4", self.data)["CFBundleDocumentTypes"]
        # macOS ignores extensions in an entry that also names content types.
        self.assertNotIn("CFBundleTypeExtensions", broad)
        self.assertNotIn("LSItemContentTypes", exact)
        self.assertEqual({broad["LSHandlerRank"], exact["LSHandlerRank"]}, {"Alternate"})
        for extension in ("mkv", "webm", "flac", "m3u8", "fioqueue"):
            self.assertIn(extension, exact["CFBundleTypeExtensions"])

    def test_lossless_icon(self):
        data = bytes(range(16))
        encoded = png(2, data)
        self.assertTrue(encoded.startswith(b"\x89PNG\r\n\x1a\n"))
        index = encoded.index(b"IDAT")
        length, = struct.unpack(">I", encoded[index-4:index])
        self.assertEqual(zlib.decompress(encoded[index+4:index+4+length]),
                         b"\x00" + data[:8] + b"\x00" + data[8:])
        with self.assertRaises(ValueError):
            png(2, data[:-1])

    def test_a_window_must_draw_and_select_timed_tracks(self):
        report = {"platform": "macos", "render": "opengl", "mapped": True, "changed_samples": 3, "frames_after_load": 3,
                  "position": 0.6, "audio_active": True, "captions_active": True, "chapter_count": 2,
                  "color_pixels": 48}
        validate_draws(report, False)
        with self.assertRaises(ValueError):
            validate_draws(report, True)
        for invalid in ({"frames_after_load": 1}, {"mapped": False}, {"changed_samples": 0}, {"position": 0.0}, {"audio_active": False},
                        {"captions_active": False}, {"chapter_count": 0}, {"platform": "linux"}):
            with self.assertRaises(ValueError):
                validate_draws(dict(report, **invalid), False)

    def test_subtitles_and_draw_callbacks_do_not_excuse_a_blank_picture(self):
        for mode in ("opengl", "software"):
            report = {"platform": "macos", "render": mode, "mapped": True, "changed_samples": 3, "frames_after_load": 6,
                      "position": 0.4, "audio_active": True, "captions_active": True, "chapter_count": 2}
            with self.assertRaises(ValueError):
                validate_draws(report, mode == "software")
            for count in (0, 12, -1, True, "1", None):
                with self.assertRaises(ValueError):
                    validate_draws(dict(report, color_pixels=count), mode == "software")
            validate_draws(dict(report, color_pixels=24), mode == "software")

    def test_other_host_and_wrong_frame_are_not_valid_mac_evidence(self):
        marker = {"platform": "macos", "render": "software-offscreen",
                  "decoded_frames": [76, 77], "seconds": [3.04, 3.08]}
        validate_probe(marker)
        for invalid in ({"platform": "linux"}, {"decoded_frames": [75, 77]},
                        {"render": "none"}, {"seconds": [3, 3.08]}):
            with self.assertRaises(ValueError):
                validate_probe(dict(marker, **invalid))


if __name__ == "__main__":
    unittest.main()
