use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:app.manifest");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/Atmosphere.ico");
    println!("cargo:rerun-if-changed=src/scene.hlsl");
    println!("cargo:rerun-if-changed=src/bc_compress.hlsl");
    println!("cargo:rerun-if-changed=ui/dist/index.html");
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
    // Keep the PE version resource, UI, CLI and updater on the same Cargo version.
    println!("cargo:rerun-if-changed=Cargo.toml");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let parts = ["MAJOR", "MINOR", "PATCH"].map(|part| {
        env::var(format!("CARGO_PKG_VERSION_{part}"))
            .unwrap()
            .parse::<u16>()
            .expect("PE version component must fit u16")
    });
    fs::write(
        out_dir.join("atmosphere_version.h"),
        format!(
            "#define ATMOSPHERE_VERSION_NUM {},{},{},0\n#define ATMOSPHERE_VERSION_STR \"{}\"\n",
            parts[0], parts[1], parts[2], version
        ),
    )
    .unwrap();
    let res = out_dir.join("app.res");
    assert!(
        Command::new(sdk_tool("rc.exe"))
            .args(["/nologo", "/I"])
            .arg(&out_dir)
            .arg("/fo")
            .arg(&res)
            .arg("app.rc")
            .status()
            .unwrap()
            .success(),
        "Failed to compile the application resources"
    );
    println!("cargo:rustc-link-arg={}", res.display());
    let compiler = env::var_os("FXC")
        .map(PathBuf::from)
        .unwrap_or_else(|| sdk_tool("fxc.exe"));
    for stage in [
        "vs",
        "ps",
        "spriteVS",
        "spritePS",
        "previewPS",
        "bgPS",
        "gradientPS",
        "cloudNoisePS",
        "weatherPS",
    ] {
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
    // The rare fully blended legacy weather frame has no inactive layer to skip.
    // Use the original unbranched pixel shaders for that case.
    for (stage, variant, define) in [
        ("ps", "full-mix", "ATMOSPHERE_FULL_MIX=1"),
        ("spritePS", "full-mix", "ATMOSPHERE_FULL_MIX=1"),
        ("ps", "snow-day", "ATMOSPHERE_SNOW_DAY=1"),
        ("ps", "scaled-snow", "ATMOSPHERE_SCALED_SNOW=1"),
    ] {
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{stage}-{variant}"));
        assert!(
            Command::new(&compiler)
                .args([
                    "/nologo",
                    "/O3",
                    "/Qstrip_reflect",
                    "/D",
                    define,
                    "/E",
                    stage,
                    "/T",
                    "ps_5_0",
                    "/Fo"
                ])
                .arg(out)
                .arg("src/scene.hlsl")
                .status()
                .unwrap()
                .success()
        );
    }
    // Cached-background variants sample pre-composited screen-res RGB from t25.
    for stage in ["ps", "spritePS"] {
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{stage}-cached"));
        assert!(
            Command::new(&compiler)
                .args([
                    "/nologo",
                    "/O3",
                    "/Qstrip_reflect",
                    "/D",
                    "ATMOSPHERE_CACHED_BG=1",
                    "/E",
                    stage,
                    "/T",
                    "ps_5_0",
                    "/Fo"
                ])
                .arg(out)
                .arg("src/scene.hlsl")
                .status()
                .unwrap()
                .success()
        );
    }
    for stage in ["bc7CS", "bc4CS"] {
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
                    "cs_5_0",
                    "/Fo"
                ])
                .arg(out)
                .arg("src/bc_compress.hlsl")
                .status()
                .unwrap()
                .success()
        );
    }
}
