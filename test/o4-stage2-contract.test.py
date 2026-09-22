import json
import hashlib
import pathlib
import tarfile
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]


class O4Stage2Contract(unittest.TestCase):
    def test_rc3_identity_is_consistent(self):
        self.assertEqual(json.loads((ROOT / "package.json").read_text())["version"], "0.1.0-rc.12")
        self.assertEqual(json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())["version"], "0.1.0-rc.12")
        self.assertIn('version = "0.1.0-rc.12"', (ROOT / "src-tauri/Cargo.toml").read_text())

    def test_frozen_plugin_preset(self):
        presets = json.loads((ROOT / "src-tauri/resources/preset-plugins.json").read_text())
        by_id = {item["id"]: item for item in presets}
        self.assertEqual(by_id["hanamesh-core"]["spec"], "hanamesh-core@0.2.0-rc.30")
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
                "hanamesh-core-0.2.0-rc.30.tgz",
                "27d6c2947ce990b906b494669f6bea5b7243bda92ccb9bbbfaab15673dd2fd15",
            ),
            "hanamesh-usage": (
                "hanamesh-usage-0.2.0-rc.7.tgz",
                "ced64f4634a7261bd4cacd823efafc1f14d1fd1fbc1408406a8435535f9038bd",
            ),
            "@hanamesh/dsh-app-host": (
                "hanamesh-dsh-app-host-0.1.0-rc.31.tgz",
                "dad07c3939d301cfa0f1a2cd8be514380aee2d37ce394ed42b1ad8b9ad40c50c",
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

    def test_environment_matrix_and_simulation_are_recorded(self):
        acceptance = (ROOT / "docs/acceptance/O4.md").read_text()
        for required in (
            "## PLAT / ENV-SIM (rc.3)",
            "macOS arm64（14+）",
            "macOS x64（13+）",
            "Windows 10/11 x64",
            "Linux x64（glibc ≥ 2.31）",
            "Linux arm64 / Windows arm64",
            "ENV-SIM-01",
            "ENV-SIM-02",
            "ENV-SIM-03",
            "ENV-SIM-04",
            "ENV-SIM-05",
        ):
            self.assertIn(required, acceptance)
        self.assertRegex(acceptance, r"\| macOS arm64（14\+） \| PASS \|")
        for platform in (
            "macOS x64（13+）",
            "Windows 10/11 x64",
            "Linux x64（glibc ≥ 2.31）",
            "Linux arm64 / Windows arm64",
        ):
            self.assertIn(f"| {platform} | NOT_RUN | `ENV-MACHINES` |", acceptance)
        for simulation in (
            "ENV-SIM-01",
            "ENV-SIM-02",
            "ENV-SIM-03",
            "ENV-SIM-04",
            "ENV-SIM-05",
        ):
            self.assertRegex(acceptance, rf"\| {simulation} \|[^\n]+\| PASS(?: \([^\n]+\))? \|")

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
        self.assertIn('get("hanamesh")', overlay)
        self.assertIn('get("library")', overlay)
        self.assertIn('get("registry")', overlay)
        self.assertIn('get("allowPrerelease")', overlay)
        self.assertIn("spawnSync(process.execPath, [target, ...process.argv.slice(2)]", overlay)
        self.assertIn("${nodeDir}${delimiter}${inherited}", overlay)
        self.assertIn("replace_file_atomically", overlay)
        self.assertIn("incomplete managed block", overlay)

        upstream = (ROOT / "docs/UPSTREAM.md").read_text()
        acceptance = (ROOT / "docs/acceptance/O4.md").read_text()
        for document in (upstream, acceptance):
            self.assertIn("hanamesh.library.registry", document)
            self.assertIn("hanamesh.library.allowPrerelease", document)
            self.assertIn("https://registry.npmjs.org", document)
        self.assertIn("本轮无", acceptance)

    def test_process_platform_has_windows_macos_and_linux_launchers(self):
        opener = (ROOT / "packages/dsh-tauri/src/host/utils/open.ts").read_text()
        for required in (
            "process.platform === 'win32'",
            "process.platform === 'darwin'",
            "rundll32.exe",
            "open",
            "xdg-open",
        ):
            self.assertIn(required, opener)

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
