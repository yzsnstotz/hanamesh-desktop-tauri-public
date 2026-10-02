import json
import hashlib
import pathlib
import tarfile
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]


class O4Stage2Contract(unittest.TestCase):
    def test_rc3_identity_is_consistent(self):
        # The invariant is that the three version sources agree (the literal went stale every rc).
        version = json.loads((ROOT / "package.json").read_text())["version"]
        self.assertRegex(version, r"^0\.1\.0-rc\.\d+$")
        self.assertEqual(json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())["version"], version)
        self.assertIn(f'version = "{version}"', (ROOT / "src-tauri/Cargo.toml").read_text())

    def test_frozen_plugin_preset(self):
        presets = json.loads((ROOT / "src-tauri/resources/preset-plugins.json").read_text())
        by_id = {item["id"]: item for item in presets}
        self.assertEqual(by_id["hanamesh-core"]["spec"], "hanamesh-core@0.2.0-rc.46")
        self.assertTrue(by_id["hanamesh-core"]["defaultChecked"])
        self.assertEqual(by_id["dsh-plugin-tether"]["spec"], "dsh-plugin-tether@0.1.14")
        self.assertEqual(
            by_id["dsh-coding-subscription-oauth"]["spec"],
            "dsh-coding-subscription-oauth@0.8.5",
        )
        self.assertEqual(by_id["dshmarket"]["spec"], "dshmarket@1.47.0")

    def test_dshmarket_is_not_checked_by_default_in_the_first_run_wizard(self):
        """rc.13：dshmarket 与 HanaMesh 市场（app-host 的 `market` 席位）只能其一，
        首启向导因此不替用户勾它；仍列在清单里，用户可手动勾。向导的默认勾选规则是
        `recommended || fix || defaultChecked`（src/layout/components/setup-preinstall.tsx），
        三者缺省皆为 false，所以「不勾」= 三个字段都不出现。HanaMesh 套件不受影响。"""
        presets = json.loads((ROOT / "src-tauri/resources/preset-plugins.json").read_text())
        by_id = {item["id"]: item for item in presets}
        market = by_id["dshmarket"]
        for flag in ("recommended", "fix", "defaultChecked"):
            self.assertFalse(market.get(flag, False), f"dshmarket must not be {flag}")
        self.assertTrue(by_id["hanamesh-core"].get("defaultChecked", False))
        wizard = (ROOT / "src/layout/components/setup-preinstall.tsx").read_text()
        self.assertIn("p.recommended || p.fix || p.defaultChecked", wizard)

    def test_restart_deep_link_and_in_shell_bridge_are_wired(self):
        """rc.13：`hanamesh://restart` 有两条入口——系统级深链（deep_link.rs 的 restart 分支）
        与壳内 iframe 的 postMessage 桥（WKWebView 不会把 iframe 内发起的自定义 scheme 交给
        系统）。两条都汇到同一个 `store.harness.restart()`；非法 host 仍记 REJECTED。"""
        deep_link = (ROOT / "src-tauri/src/desktop/deep_link.rs").read_text()
        self.assertIn('"restart" => Some(DeepLinkAction::Restart)', deep_link)
        self.assertIn('"bound" => Some(DeepLinkAction::Bound)', deep_link)
        self.assertIn("HANAMESH_DEEP_LINK_REJECTED", deep_link)
        self.assertIn("HANAMESH_RESTART_ACCEPTED", deep_link)
        self.assertIn("take_hanamesh_restart_pending", deep_link)
        builder = (ROOT / "src-tauri/src/desktop/builder.rs").read_text()
        self.assertIn("deep_link::take_hanamesh_restart_pending", builder)
        iframe = (ROOT / "src/layout/components/iframe.tsx").read_text()
        self.assertIn("case 'hanamesh://restart':", iframe)
        self.assertIn("useListen('hanamesh-restart'", iframe)
        self.assertIn("take_hanamesh_restart_pending", iframe)
        self.assertEqual(iframe.count("void store.harness.restart()"), 3)

    def test_default_core_suite_is_bundled_for_offline_install(self):
        presets = json.loads((ROOT / "src-tauri/resources/preset-plugins.json").read_text())
        core = next(item for item in presets if item["id"] == "hanamesh-core")
        bundle = core["bundled"]
        expected = {
            "hanamesh-core": (
                "hanamesh-core-0.2.0-rc.46.tgz",
                "829999514a61d4db3b54416479f25f744ac811a433fc44f1b10fe0deb0d3f416",
            ),
            "hanamesh-usage": (
                "hanamesh-usage-0.2.0-rc.10.tgz",
                "c69c97a93eb5ad167b60a8ec0000a954e809f291879992b9eb24078d7756864e",
            ),
            "@hanamesh/dsh-app-host": (
                "hanamesh-dsh-app-host-0.1.0-rc.41.tgz",
                "457b0c9690776d6762e374453f64780fcca9529b730ab506b45766055bb37134",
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
        app_host_pkg = package_json(expected["@hanamesh/dsh-app-host"][0])
        zod_pkg = package_json(expected["zod"][0])
        self.assertEqual(core_pkg["dependencies"]["hanamesh-usage"], usage_pkg["version"])
        self.assertEqual(core_pkg["dependencies"]["@hanamesh/dsh-app-host"], app_host_pkg["version"])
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
