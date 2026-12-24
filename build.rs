use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:app.manifest");
    println!("cargo:rerun-if-changed=src/scene.hlsl");
    println!("cargo:rerun-if-env-changed=FXC");
    let compiler = env::var_os("FXC").map(PathBuf::from).unwrap_or_else(|| {
        let root =
            PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join(r"Windows Kits\10\bin");
        fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|e| e.path().join("x64/fxc.exe"))
            .filter(|x| x.exists())
            .max()
            .expect("Install Windows SDK or set FXC")
    });
    for stage in ["vs", "ps"] {
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(stage);
        assert!(
            Command::new(&compiler)
                .args([
                    "/nologo",
                    "/O3",
                    "/Qstrip_reflect",
                    "/E",
                    stage,
                    "/T",
                    &format!("{stage}_5_0"),
                    "/Fo"
                ])
                .arg(out)
                .arg("src/scene.hlsl")
                .status()
                .unwrap()
                .success()
        );
    }
}
