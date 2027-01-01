//! Gives the Windows programs their icons, their version and their manifest.
use std::path::PathBuf;
fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/graphics.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    program("motion-picture-pro", "Motion Picture Pro", "icon");
    program("motion-graphics-pro", "Motion Graphics Pro", "graphics");
}
fn program(file: &str, name: &str, icon: &str) {
    let get = |n: &str| std::env::var(n).unwrap();
    let (here, out) = (PathBuf::from(get("CARGO_MANIFEST_DIR")), PathBuf::from(get("OUT_DIR")));
    let version = get("CARGO_PKG_VERSION");
    let numbers = format!("{},{},{},0", get("CARGO_PKG_VERSION_MAJOR"), get("CARGO_PKG_VERSION_MINOR"), get("CARGO_PKG_VERSION_PATCH"));
    let path = |p: &str| here.join(p).to_string_lossy().replace('\\', "/");
    let text = format!(
        "#pragma code_page(65001)\n1 ICON \"{}\"\n1 24 \"{}\"\n1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nFILEOS 0x40004\nFILETYPE 1\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904b0\"\nBEGIN\n{}END\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x409, 1200\nEND\nEND\n",
        path(&format!("assets/{icon}.ico")),
        path("app.manifest"),
        [
            ("ProductName", name),
            ("FileDescription", name),
            ("FileVersion", &version),
            ("ProductVersion", &version),
            ("OriginalFilename", &format!("{name}.exe")),
            ("LegalCopyright", "Motion Picture Pro contributors, GPL-3.0-or-later"),
        ]
        .iter()
        .map(|(k, v)| format!("VALUE \"{k}\", \"{v}\"\n"))
        .collect::<String>(),
    );
    let (rc, res) = (out.join(format!("{icon}.rc")), out.join(format!("{icon}.res.o")));
    std::fs::write(&rc, text).unwrap();
    let tool = std::env::var("WINDRES").unwrap_or("x86_64-w64-mingw32-windres".into());
    let ok = std::process::Command::new(&tool).arg(&rc).args(["-O", "coff", "-o"]).arg(&res).status();
    assert!(ok.is_ok_and(|s| s.success()), "{tool} could not make the resources");
    println!("cargo:rustc-link-arg-bin={file}={}", res.display());
}
