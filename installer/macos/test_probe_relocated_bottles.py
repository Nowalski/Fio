import unittest
from pathlib import Path
from unittest.mock import patch
import probe_relocated_bottles as p

class RelocationFixture(unittest.TestCase):
    def test_weak_and_reexported_imports_are_seen_even_if_not_in_first_ld_list(self):
        report="\n".join([
            "Load command 0","  cmd LC_ID_DYLIB","   name /path/original.dylib (offset 24)",
            "Load command 1","  cmd LC_LOAD_WEAK_DYLIB","   name @rpath/dylib.dylib (offset 24)",
            "Load command 2","  cmd LC_RPATH","   path /usr/lib/swift (offset 12)",
            "Load command 3","  cmd LC_REEXPORT_DYLIB","   name /usr/lib/libSystem.B.dylib (offset 24)",
        ])
        with patch.object(p,"run",return_value=report):
            found=p.deps(Path("test.dylib"))
        self.assertEqual(found,{"imports":["@rpath/dylib.dylib","/usr/lib/libSystem.B.dylib"],
                                "search":["/usr/lib/swift"],"id":["/path/original.dylib"]})
    def test_system_edge_and_rejected_nested_loader_search(self):
        self.assertEqual(p.resolve("/usr/lib/libSystem.B.dylib",Path("/ignored/a"),[]),"/usr/lib/libSystem.B.dylib")
        with self.assertRaisesRegex(ValueError,"Unsupported fixture edge"):
            p.resolve("@executable_path/unknown.dylib",Path("/ignored/a"),["/usr/lib"])
    def test_absolute_and_loader_relative_anchors(self):
        self.assertEqual(p.anchored("@loader_path/lib.dylib",Path("fixture/app")) ,Path("fixture/lib.dylib"))
        self.assertIsNone(p.anchored("@rpath/lib.dylib",Path("fixture/app")))

if __name__=="__main__":
    unittest.main()
