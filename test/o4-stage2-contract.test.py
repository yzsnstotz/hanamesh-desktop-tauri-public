import json
import pathlib
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]


class O4Stage2Contract(unittest.TestCase):
    def test_rc2_identity_is_consistent(self):
        self.assertEqual(json.loads((ROOT / "package.json").read_text())["version"], "0.1.0-rc.2")
        self.assertEqual(json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())["version"], "0.1.0-rc.2")
        self.assertIn('version = "0.1.0-rc.2"', (ROOT / "src-tauri/Cargo.toml").read_text())

    def test_frozen_plugin_preset(self):
        presets = json.loads((ROOT / "src-tauri/resources/preset-plugins.json").read_text())
        by_id = {item["id"]: item for item in presets}
        self.assertEqual(by_id["hanamesh-core"]["spec"], "hanamesh-core@0.2.0-rc.16")
        self.assertTrue(by_id["hanamesh-core"]["defaultChecked"])
        self.assertEqual(by_id["dsh-plugin-tether"]["spec"], "dsh-plugin-tether@0.1.14")
        self.assertEqual(
            by_id["dsh-coding-subscription-oauth"]["spec"],
            "dsh-coding-subscription-oauth@0.8.5",
        )
        self.assertEqual(by_id["dshmarket"]["spec"], "dshmarket@1.47.0")

    def test_shell_overlay_and_market_registry_are_owned_by_shell(self):
        launch = (ROOT / "src-tauri/src/service/workflow/launch.rs").read_text()
        self.assertIn("DSHM_REGISTRY_URL", launch)
        self.assertIn("https://market.hanamesh.com/plugins.json", launch)
        self.assertIn("--patch", launch)
        overlay = (ROOT / "src-tauri/src/service/workflow/hanamesh_overlay.rs").read_text()
        self.assertIn("https://market.hanamesh.com/catalog-source.json", overlay)
        self.assertIn("profile_dir", overlay)
        self.assertIn("profile_name", overlay)
        self.assertIn("node_binary", overlay)
        self.assertIn("dsh_bin", overlay)

    def test_deep_link_and_offline_runtime_are_wired(self):
        cargo = (ROOT / "src-tauri/Cargo.toml").read_text()
        self.assertIn("tauri-plugin-deep-link", cargo)
        conf = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())
        self.assertEqual(conf["plugins"]["deep-link"]["desktop"]["schemes"], ["hanamesh"])
        self.assertTrue((ROOT / "src-tauri/src/desktop/deep_link.rs").is_file())
        self.assertTrue((ROOT / "scripts/o4/stage-runtime.sh").is_file())
        lock = json.loads((ROOT / "src-tauri/resources/hanamesh-runtime.lock.json").read_text())
        self.assertEqual(lock["pnpm"]["version"], "11.7.0")


if __name__ == "__main__":
    unittest.main()
