include!("../../packaging/windows/about.rs");

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/about.rs");
    pack("Shiomi", "shiomi.exe", &["icons/shiomi.ico", "icons/tray-white.ico", "icons/tray-dark.ico"], "");
}
