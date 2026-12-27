"""Link rules of after-release.py; no network and no files are touched."""
import importlib.util
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location(
    "after_release", Path(__file__).with_name("after-release.py")
)
after = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(after)

BASE = "https://github.com/Nowalski/Fio/releases"
DEB = f"{BASE}/download/v1.2.3/fio-player_1.2.3_amd64.deb"
PAGE = f'''<a href="{BASE}/download/v1.2.3/Fio-1.2.3-Setup-x64.msi">
<a href="{DEB}"> run `sudo apt install ./fio-player_1.2.3_amd64.deb`
<a href="{BASE}/tag/v1.2.3">'''


class TestLinks(unittest.TestCase):
    def test_every_link_moves(self):
        self.assertEqual(after.links(PAGE, "1.2.4"), PAGE.replace("1.2.3", "1.2.4"))

    def test_a_release_without_a_deb_keeps_the_last_one(self):
        page = after.links(PAGE, "1.2.4", deb=False)
        self.assertIn("v1.2.4/Fio-1.2.4-Setup-x64.msi", page)
        self.assertIn("tag/v1.2.4", page)
        self.assertIn(DEB, page)
        self.assertIn("./fio-player_1.2.3_amd64.deb", page)

    def test_the_next_release_with_a_deb_catches_up(self):
        behind = after.links(PAGE, "1.2.4", deb=False)
        self.assertEqual(after.links(behind, "1.2.5"), PAGE.replace("1.2.3", "1.2.5"))


if __name__ == "__main__":
    unittest.main()
