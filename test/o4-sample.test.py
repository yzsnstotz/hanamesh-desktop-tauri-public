import importlib.util
import pathlib
import unittest


SCRIPT = pathlib.Path(__file__).parents[1] / "scripts" / "o4" / "sample.py"


class SampleScriptTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        spec = importlib.util.spec_from_file_location("o4_sample", SCRIPT)
        cls.module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.module)

    def test_groups_tauri_and_owned_children(self):
        group = self.module.process_group
        self.assertEqual(group("/tmp/HanaMesh.app/Contents/MacOS/HanaMesh"), "main")
        self.assertEqual(group("node /tmp/dsh/lib/bin.js --port 34580"), "dsh-node")
        self.assertEqual(group("node /tmp/dsh-app-host/dist/guardian.js"), "app-guardian")
        self.assertEqual(group("python3 -I -c ... vibe-trading serve"), "app-vibe")

    def test_descendants_include_recursive_children_and_profile_orphans(self):
        rows = [
            (10, 1, 100, 0.0, "HanaMesh"),
            (11, 10, 20, 0.0, "node dsh"),
            (12, 11, 30, 0.0, "node guardian"),
            (99, 1, 40, 0.0, "/tmp/o4/home/orphan"),
            (100, 1, 50, 0.0, "unrelated"),
        ]
        self.assertEqual(
            self.module.selected_pids(rows, {10}, "/tmp/o4/home"),
            {10, 11, 12, 99},
        )

    def test_sampler_and_its_children_are_excluded(self):
        rows = [
            (10, 1, 100, 0.0, "HanaMesh"),
            (11, 10, 20, 0.0, "node dsh"),
            (90, 1, 16, 0.0, "python sample.py --isolated-path /tmp/o4/home"),
            (91, 90, 2, 0.0, "sysctl -n vm.swapusage"),
            (99, 1, 40, 0.0, "/tmp/o4/home/orphan"),
        ]
        self.assertEqual(
            self.module.selected_pids(rows, {10}, "/tmp/o4/home", {90}),
            {10, 11, 99},
        )


if __name__ == "__main__":
    unittest.main()
