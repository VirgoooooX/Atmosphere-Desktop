//! Local-only recovery of the exact v0.2.2 embedded package. Never run the old executable.
use crate::{
    model::{self, Config},
    pack, update,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const SIZE: usize = 27_788_939;
const HASH: &str = "968f41edafbd7f39fb027d04ee7a729250a76e1df4471ee5a6eff5de84ffe2ba";
const HEADER: &[u8] = b"\xfe\x50\xca\xb5{\"format\":3,\"id\":\"mountain\"";

fn known(data: &[u8]) -> bool {
    data.len() == SIZE
        && update::sha256(data).as_deref() == Ok(HASH)
        && pack::parse(data)
            .is_ok_and(|(m, _)| m.id == "mountain" && m.format == 3 && m.version == 5)
}

fn extract(exe: &[u8]) -> Option<&[u8]> {
    if !exe.starts_with(b"MZ") {
        return None;
    }
    let mut rest = exe;
    while rest.len() >= SIZE {
        let start = rest[..=rest.len() - SIZE]
            .iter()
            .position(|b| *b == HEADER[0])?;
        rest = &rest[start..];
        if rest.starts_with(HEADER) && known(&rest[..SIZE]) {
            return Some(&rest[..SIZE]);
        }
        rest = &rest[1..];
    }
    None
}
pub fn known_upgrade(old: &Path) -> bool {
    model::read_package(&old.to_string_lossy()).is_ok_and(|exe| extract(&exe).is_some())
}
pub fn usable(path: &Path) -> bool {
    model::read_package(&path.to_string_lossy()).is_ok_and(|data| {
        known(&data)
            || pack::parse(&data)
                .is_ok_and(|(m, _)| m.id.eq_ignore_ascii_case("mountain") && m.version > 5)
    })
}
pub fn protect(path: &Path) -> Result<(), String> {
    if path.try_exists().map_err(|e| e.to_string())? {
        let backup = path.with_extension("atmos.pre-0.3");
        let bytes = model::read_package(&path.to_string_lossy())?;
        if bytes.len() > 128 << 20 {
            return Err("同名文件过大，已停止恢复".into());
        }
        if backup.exists() {
            if model::read_package(&backup.to_string_lossy())
                .ok()
                .as_deref()
                != Some(&bytes)
            {
                return Err("同名文件备份冲突，已停止恢复".into());
            }
        } else {
            use std::io::Write;
            fs::File::create_new(&backup)
                .and_then(|mut f| {
                    f.write_all(&bytes)?;
                    f.sync_all()
                })
                .map_err(|e| format!("无法备份同名文件：{e}"))?;
        }
    }
    Ok(())
}
fn install(old: &Path, target: &Path) -> Result<(), String> {
    if usable(target) {
        return Ok(());
    }
    let exe = model::read_package(&old.to_string_lossy())?;
    let data = extract(&exe).ok_or("旧程序没有可验证的场景包")?;
    protect(target)?;
    model::save_to_path(target, data).map_err(|e| e.to_string())
}
pub fn installer(old: &Path) -> Result<(), String> {
    if !old.is_absolute()
        || !old.is_file()
        || old
            .file_name()
            .is_none_or(|x| !x.eq_ignore_ascii_case("Atmosphere.exe"))
    {
        return Err("无效旧程序".into());
    }
    let cfg = match fs::read(model::path("settings.json")) {
        Ok(bytes) => Config::parse_settings(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !known_upgrade(old) {
                return Err("无法识别旧程序".into());
            }
            model::save("legacy-mountain", b"1").map_err(|e| e.to_string())?;
            Config::parse_settings(b"{}")?
        }
        Err(e) => return Err(e.to_string()),
    };
    if !cfg.mountain_pending {
        return Ok(());
    }
    let local = old.parent().unwrap().join("scenes/mountain.atmos");
    let user = model::path("scenes/mountain.atmos");
    if !local.exists()
        && (usable(&user) || (!user.exists() && usable(&model::legacy_scene_path("mountain"))))
    {
        return Ok(());
    }
    match install(old, &local) {
        Err(_) if !local.exists() => install(old, &user),
        other => other,
    }
}

pub fn restore(cfg: &mut Config, backup: Option<PathBuf>) {
    let local = model::find_scene_file("mountain").unwrap_or_else(|| model::scene_path("mountain"));
    if !cfg.references_mountain()
        || usable(&local)
        || backup.is_some_and(|old| install(&old, &local).is_ok())
    {
        cfg.mountain_pending = false;
        cfg.needs_save = true;
    }
}
#[test]
fn only_exact_known_package_is_accepted() {
    let mut exe = b"MZdummy".to_vec();
    exe.extend_from_slice(pack::BUILTIN);
    assert!(extract(&exe).is_some());
    *exe.last_mut().unwrap() ^= 1;
    assert!(extract(&exe).is_none());
    assert!(extract(&exe[..80]).is_none());
}
