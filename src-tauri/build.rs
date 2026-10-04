fn main() {
    println!("cargo:rerun-if-env-changed=HANAMESH_DESKTOP_UPDATE_ENDPOINT");
    println!("cargo:rerun-if-env-changed=HANAMESH_DESKTOP_UPDATE_PUBKEY");
    tauri_build::build()
}
