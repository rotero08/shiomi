/// Packs the icons and the name into a program for Windows. The number 1 is the icon that its window takes. `more`: other
/// lines of the same kind.
fn pack(name: &str, file: &str, icons: &[&str], more: &str) {
    use std::{env::var, fs, path::Path};

    for icon in icons {
        println!("cargo:rerun-if-changed={icon}");
    }
    if var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let of = |name: &str| var(name).unwrap_or_else(|_| panic!("cargo says no {name}"));
    let version = of("CARGO_PKG_VERSION");
    let numbers = format!("{},0", version.replace('.', ","));
    // In this kind of file a backslash has a meaning of its own.
    let place = |icon: &str| Path::new(&of("CARGO_MANIFEST_DIR")).join(icon).display().to_string().replace('\\', "/");
    let icons: String = (1..).zip(icons).map(|(number, icon)| format!("{number} ICON \"{}\"\n", place(icon))).collect();
    let text = format!(
        "{icons}{more}
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
    BLOCK \"StringFileInfo\"
    BEGIN
        BLOCK \"040904B0\"
        BEGIN
            VALUE \"FileDescription\", \"{name}\"
            VALUE \"ProductName\", \"{name}\"
            VALUE \"OriginalFilename\", \"{file}\"
            VALUE \"LegalCopyright\", \"GPL-3.0-only\"
            VALUE \"FileVersion\", \"{version}\"
            VALUE \"ProductVersion\", \"{version}\"
        END
    END
    BLOCK \"VarFileInfo\"
    BEGIN
        VALUE \"Translation\", 0x409, 1200
    END
END
"
    );
    let to = Path::new(&of("OUT_DIR")).join("about.rc");
    fs::write(&to, text).expect("write about.rc");
    embed_resource::compile(&to, embed_resource::NONE).manifest_required().expect("pack the icon");
}
