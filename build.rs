use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:app.manifest");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=Atmosphere-D1/desktop/Atmosphere.ico");
    println!("cargo:rerun-if-changed=src/scene.hlsl");
    println!("cargo:rerun-if-env-changed=FXC");
    let sdk_tool = |name: &str| {
        let root =
            PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join(r"Windows Kits\10\bin");
        fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|e| e.path().join("x64").join(name))
            .filter(|x| x.exists())
            .max()
            .unwrap_or_else(|| panic!("Windows SDK tool {name} not found"))
    };
    let res = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("app.res");
    assert!(
        Command::new(sdk_tool("rc.exe"))
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg("app.rc")
            .status()
            .unwrap()
            .success(),
        "Failed to compile the application icon"
    );
    println!("cargo:rustc-link-arg={}", res.display());
    let compiler = env::var_os("FXC")
        .map(PathBuf::from)
        .unwrap_or_else(|| sdk_tool("fxc.exe"));
    for stage in ["vs", "ps", "spriteVS", "spritePS"] {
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
                    if stage.to_lowercase().ends_with("vs") {
                        "vs_5_0"
                    } else {
                        "ps_5_0"
                    },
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
