// Packs the built launcher into the setup exe, and adds the icon, version info and the
// manifest (modern Windows controls).
use std::path::PathBuf;

fn main() {
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    // next to launcher-rs here; inside the launcher's repo (setup\) on GitHub
    let up = here.parent().unwrap();
    let launcher = if up.join("launcher-rs").is_dir() { up.join("launcher-rs") } else { up.to_path_buf() };
    let payload = std::env::var("MK_PAYLOAD").map(PathBuf::from).unwrap_or_else(|_| launcher.join("target").join("release").join("project-mk-launcher.exe"));
    assert!(payload.is_file(), "build the launcher first: {}", payload.display());
    println!("cargo:rerun-if-changed={}", payload.display());
    println!("cargo:rerun-if-env-changed=MK_PAYLOAD");
    println!("cargo:rustc-env=MK_PAYLOAD_PATH={}", payload.display());
    let toml = std::fs::read_to_string(launcher.join("Cargo.toml")).unwrap();
    let ver = toml.lines().find_map(|l| l.strip_prefix("version = \"")).map(|v| v.trim_end_matches('"').to_string()).unwrap();
    println!("cargo:rustc-env=MK_VERSION={ver}");
    println!("cargo:rerun-if-changed={}", launcher.join("Cargo.toml").display());
    // setup.res is made by build-setup.ps1 (rc.exe): icon and version info
    let res = here.join("setup.res");
    println!("cargo:rerun-if-changed={}", res.display());
    if res.is_file() {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
}
