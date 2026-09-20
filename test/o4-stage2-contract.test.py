import json
import hashlib
import pathlib
import tarfile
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
        self.assertEqual(by_id["hanamesh-core"]["spec"], "hanamesh-core@0.2.0-rc.17")
        self.assertTrue(by_id["hanamesh-core"]["defaultChecked"])
        self.assertEqual(by_id["dsh-plugin-tether"]["spec"], "dsh-plugin-tether@0.1.14")
        self.assertEqual(
            by_id["dsh-coding-subscription-oauth"]["spec"],
            "dsh-coding-subscription-oauth@0.8.5",
        )
        self.assertEqual(by_id["dshmarket"]["spec"], "dshmarket@1.47.0")

    def test_default_core_suite_is_bundled_for_offline_install(self):
        presets = json.loads((ROOT / "src-tauri/resources/preset-plugins.json").read_text())
        core = next(item for item in presets if item["id"] == "hanamesh-core")
        bundle = core["bundled"]
        expected = {
            "hanamesh-core": (
                "hanamesh-core-0.2.0-rc.17.tgz",
                "9a0089cba96c289dff810a84b55b00d938ba585194bf82edf56ce0fdb30d0deb",
            ),
            "hanamesh-usage": (
                "hanamesh-usage-0.2.0-rc.5.tgz",
                "d0e66da926174e5bf8843a850601fdd39225bb69dd9e0da60ef67935ce2575b4",
            ),
            "@hanamesh/dsh-app-host": (
                "hanamesh-dsh-app-host-0.1.0-rc.16.tgz",
                "2e890db4d1c4a96c362b140fe4cba02f7c5cb18ef4f00fe8b536735a266a3940",
            ),
            "@hanamesh/lib-provision": (
                "hanamesh-lib-provision-0.1.0-rc.1.tgz",
                "386d57361ccc3c8578f54cad8137acc291dd72e01b3ff987e65dfaa716f2e0b0",
            ),
            "zod": (
                "zod-4.5.4.tgz",
                "51f51d886af1428713bf52b4e795afa43e2b43956b8483c9a92590f4c5a7b296",
            ),
        }
        declared = {bundle["package"]: (bundle["artifact"], bundle["sha256"])}
        declared.update(
            {
                package: (artifact["artifact"], artifact["sha256"])
                for package, artifact in bundle["overrides"].items()
            }
        )
        declared.update(
            {
                package: (artifact["artifact"], artifact["sha256"])
                for package, artifact in bundle["supportDependencies"].items()
            }
        )
        self.assertEqual(
            set(bundle["supportDependencies"]), {"@hanamesh/lib-provision", "zod"}
        )
        self.assertEqual(declared, expected)
        for artifact, digest in expected.values():
            path = ROOT / "src-tauri/resources/first-party-plugins" / artifact
            self.assertTrue(path.is_file(), artifact)
            self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), digest)

        def package_json(artifact):
            with tarfile.open(
                ROOT / "src-tauri/resources/first-party-plugins" / artifact, "r:gz"
            ) as archive:
                return json.load(archive.extractfile("package/package.json"))

        core_pkg = package_json(expected["hanamesh-core"][0])
        usage_pkg = package_json(expected["hanamesh-usage"][0])
        zod_pkg = package_json(expected["zod"][0])
        self.assertEqual(core_pkg["peerDependencies"]["zod"], zod_pkg["version"])
        self.assertEqual(usage_pkg["peerDependencies"]["zod"], zod_pkg["version"])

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
