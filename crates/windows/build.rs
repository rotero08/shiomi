include!("../../packaging/windows/about.rs");

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/about.rs");
    pack("ShioCore", "shiocore-windows.exe", &["icon/shiocore.ico"], "");
}
