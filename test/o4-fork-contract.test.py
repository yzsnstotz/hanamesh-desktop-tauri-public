#!/usr/bin/env python3
import json
import pathlib
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]


class ForkContractTest(unittest.TestCase):
    def test_product_identity_and_version(self) -> None:
        package = json.loads((ROOT / "package.json").read_text())
        tauri = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())
        self.assertEqual(package["name"], "hanamesh-desktop")
        # The invariant is that the three version sources agree, not a frozen literal
        # (this assertion sat at rc.1 while the product shipped rc.2–rc.11).
        cargo = (ROOT / "src-tauri/Cargo.toml").read_text()
        self.assertRegex(package["version"], r"^0\.1\.0-rc\.\d+$")
        self.assertIn(f'version = "{package["version"]}"', cargo)
        self.assertEqual(tauri["productName"], "HanaMesh")
        self.assertEqual(tauri["identifier"], "com.hanamesh.desktop")
        self.assertEqual(tauri["version"], package["version"])

    def test_runtime_paths_and_ports_are_isolated(self) -> None:
        constants = (ROOT / "src-tauri/src/config/constants.rs").read_text()
        setting = (ROOT / "src/store/modules/setting/store.ts").read_text()
        harness = (ROOT / "src/store/modules/harness/store.ts").read_text()
        self.assertIn('DSH_HOME_DIR_NAME: &str = ".hanamesh"', constants)
        self.assertIn('DSH_HOME_DEV_DIR_NAME: &str = ".hanamesh.dev"', constants)
        self.assertIn("DSH_PORT: u16 = 34580", constants)
        self.assertIn("DSH_DEV_PORT: u16 = 34581", constants)
        self.assertIn("port: 34580", setting)
        self.assertIn("http://127.0.0.1:34580", harness)
        self.assertNotIn("pub mod migrate;", (ROOT / "src-tauri/src/service/mod.rs").read_text())

    def test_runtime_lock_is_owned_and_pinned(self) -> None:
        lock = json.loads(
            (ROOT / "src-tauri/resources/hanamesh-runtime.lock.json").read_text()
        )
        self.assertEqual(lock["schemaVersion"], 1)
        self.assertEqual(lock["dsh"]["version"], "0.1.5-alpha.1")
        self.assertEqual(lock["node"]["version"], "24.13.1")
        self.assertFalse(lock["updater"]["enabled"])
        self.assertEqual(lock["updater"]["reason"], "signing-key-not-configured")

    def test_runtime_selection_never_uses_path_or_upstream_latest(self) -> None:
        runtime = (ROOT / "src-tauri/src/config/runtime.rs").read_text()
        installable = (ROOT / "src-tauri/src/service/download/installable.rs").read_text()
        source = (ROOT / "src-tauri/src/service/core/source.rs").read_text()
        lifecycle = (ROOT / "src-tauri/src/bridge/lifecycle.rs").read_text()
        all_rust = "\n".join(
            path.read_text()
            for path in (ROOT / "src-tauri/src").rglob("*.rs")
        )
        self.assertIn("HanaMesh always executes the bundled Node runtime", runtime)
        self.assertIn("HanaMesh always executes the bundled DSH runtime", source)
        self.assertNotIn("get_local_node_path", installable)
        self.assertNotIn("fetch_dsh_pkg_version", lifecycle)
        self.assertNotIn("fetch_dsh_pkg_tags", lifecycle)
        self.assertNotIn("fetch_latest_dsh_pkg_info().await", lifecycle)
        self.assertIn("RUNTIME_NOT_DOWNLOADED", lifecycle)
        self.assertNotIn("dsh-tauri-desk/deepseek-harness-pkg", all_rust)

    def test_upstream_license_notice_exists(self) -> None:
        readme = (ROOT / "README.md").read_text()
        upstream = (ROOT / "docs/UPSTREAM.md").read_text()
        phrase = "商业化前换基座或取得书面许可"
        self.assertIn("dsh-tauri-desk/deepseek-harness-desktop", readme)
        self.assertIn(phrase, readme)
        self.assertIn("v0.15.5", upstream)
        self.assertIn("19179834e3effd8c3738af335e5c554e9437d44d", upstream)
        self.assertIn(phrase, upstream)

    def test_shell_branding_and_app_identity_are_hanamesh(self) -> None:
        builder = (ROOT / "src-tauri/src/desktop/builder.rs").read_text()
        tray = (ROOT / "src-tauri/src/desktop/linux_tray.rs").read_text()
        logger = (ROOT / "src-tauri/src/logger/mod.rs").read_text()
        index = (ROOT / "index.html").read_text()
        info = (ROOT / "src-tauri/Info.plist").read_text()
        package = json.loads((ROOT / "package.json").read_text())
        self.assertNotIn("Deepseek Harness Desktop", builder)
        self.assertNotIn("Deepseek Harness Desktop", tray)
        self.assertIn('APP_IDENTIFIER: &str = "com.hanamesh.desktop"', logger)
        self.assertIn("<title>HanaMesh</title>", index)
        self.assertIn("HanaMesh", info)
        self.assertEqual(package["description"], "HanaMesh desktop client")

    def test_desktop_updater_is_owned_and_disabled_without_signing_key(self) -> None:
        updater = (ROOT / "src-tauri/src/service/update/mod.rs").read_text()
        bridge = (ROOT / "src-tauri/src/bridge/updater.rs").read_text()
        self.assertIn(
            'REPO_URL: &str = "https://github.com/yzsnstotz/hanamesh-desktop-tauri"',
            updater,
        )
        self.assertNotIn("hairyf/deepseek-harness-desktop", updater)
        self.assertIn("UPDATE_DISABLED: signing-key-not-configured", bridge)

    def test_icon_rebuild_creates_its_temporary_directory(self) -> None:
        script = (ROOT / "scripts/rebuild-macos-icon.ts").read_text()
        self.assertIn("mkdirSync(join(root, '.tmp'), { recursive: true })", script)


if __name__ == "__main__":
    unittest.main()
