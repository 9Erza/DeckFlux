//! Optional Windows install. The only writable target is our own OBS 33 module.
use super::*;
use std::fs;
use std::io::{self, Write};
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

const DLL: &str = "deckflux-obs.dll";
const IO: &str = "error.obsInstall";
const FOREIGN: &str = "error.obsForeign";

fn directory(path: &Path, create: bool) -> Result<(), &'static str> {
    if create && !path.exists() {
        fs::create_dir(path).map_err(|_| IO)?;
    }
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() && meta.file_attributes() & 0x400 == 0 => Ok(()),
        Err(e) if !create && e.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(FOREIGN),
    }
}

// The NTFS stream travels with the DLL on rename. Refuse to replace an
// unmarked or edited file, even if it happens to have our file name.
fn receipt(path: &Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(":DeckFlux.sha256");
    name.into()
}

fn manage(root: &Path, image: &[u8], task: &str) -> Result<&'static str, &'static str> {
    let install = task == "install";
    if install && image.is_empty() {
        return Err("error.obsPackage");
    }
    let mut dir = root.to_owned();
    for component in ["obs-studio", "plugins", "deckflux-obs"] {
        dir.push(component);
        directory(&dir, install)?;
    }
    let file = dir.join(DLL);
    let status = match file.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => "absent",
        Ok(meta)
            if meta.is_file()
                && meta.file_attributes() & 0x400 == 0
                && meta.len() <= 4 * 1024 * 1024 =>
        {
            let old = fs::read(&file).map_err(|_| IO)?;
            if fs::metadata(receipt(&file)).map_err(|_| FOREIGN)?.len() != 32
                || fs::read(receipt(&file)).map_err(|_| FOREIGN)?[..] != Sha256::digest(&old)[..]
            {
                return Err(FOREIGN);
            }
            if old == image { "current" } else { "outdated" }
        }
        _ => return Err(FOREIGN),
    };
    if task == "remove" && status != "absent" {
        fs::remove_file(file).map_err(|_| IO)?;
        return Ok("absent");
    }
    if !install || status == "current" {
        return Ok(status);
    }
    directory(&dir.join("data"), true)?;
    let tmp = dir.join("deckflux-obs.new");
    if tmp.symlink_metadata().is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0) {
        let _ = fs::remove_file(&tmp);
    }
    let mut out = fs::File::create_new(&tmp).map_err(|_| IO)?;
    let stage = || -> io::Result<()> {
        out.write_all(image)?;
        out.sync_all()?;
        drop(out);
        fs::write(receipt(&tmp), Sha256::digest(image))?;
        fs::rename(&tmp, &file)
    };
    if stage().is_err() {
        let _ = fs::remove_file(tmp);
        return Err(IO);
    }
    Ok("current")
}

pub(super) fn setup(task: &str, image: &[u8]) -> Result<Value, &'static str> {
    static BUSY: Mutex<()> = Mutex::new(());
    let _guard = BUSY.try_lock().map_err(|_| IO)?;
    if !matches!(task, "status" | "install" | "remove" | "probe") {
        return Err(IO);
    }
    let mut system = System::new().map_err(|_| IO)?;
    if system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing(),
    ) == 0
    {
        return Err(IO);
    }
    let running = system.processes().values().any(|p| p.name().eq_ignore_ascii_case("obs64.exe"));
    if running && matches!(task, "install" | "remove") {
        return Err("error.obsClose");
    }
    let root = std::env::var_os("ProgramData").ok_or(IO)?;
    let status = manage(Path::new(&root), image, task)?;
    let live = crate::live().obs_snapshot().filter(|s| s.connected);
    let connection = match live {
        Some(s) if s.native => "native",
        Some(_) => "websocket",
        None => "offline",
    };
    let detected = connection == "native" || (task == "probe" && native::Bridge::open().is_ok());
    // OBS keeps its settings here from its first start.
    let installed = running
        || std::env::var_os("APPDATA").is_some_and(|p| Path::new(&p).join("obs-studio").is_dir());
    Ok(
        json!({"installed":installed,"status":status,"packaged":!image.is_empty(),"running":running,"connection":connection,"detected":detected}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn staging_preserves_foreign_files() {
        let root = std::env::temp_dir().join(format!(
            "deckflux-stage-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let dir = root.join("obs-studio/plugins/deckflux-obs");
        assert_eq!(manage(&root, b"a", "status"), Ok("absent"));
        let image = std::env::var_os("DECKFLUX_OBS_BRIDGE")
            .map(|p| fs::read(p).unwrap())
            .unwrap_or_else(|| b"a".to_vec());
        assert_eq!(manage(&root, &image, "install"), Ok("current"));
        assert_eq!(fs::read(dir.join(DLL)).unwrap(), image);
        assert_eq!(manage(&root, &image, "status"), Ok("current"));
        fs::write(dir.join("other"), "keep").unwrap();
        // A leftover staging file from an interrupted install does not block updates.
        fs::write(dir.join("deckflux-obs.new"), "stale").unwrap();
        assert_eq!(manage(&root, b"b", "status"), Ok("outdated"));
        assert_eq!(manage(&root, b"b", "install"), Ok("current"));
        assert_eq!(fs::read(dir.join(DLL)).unwrap(), b"b");
        assert_eq!(manage(&root, b"b", "remove"), Ok("absent"));
        fs::write(dir.join(DLL), "other").unwrap();
        for task in ["install", "remove"] {
            assert_eq!(manage(&root, b"b", task), Err(FOREIGN));
        }
        assert_eq!(fs::read(dir.join("other")).unwrap(), b"keep");
        assert_eq!(fs::read(dir.join(DLL)).unwrap(), b"other");
        fs::remove_dir_all(root).unwrap();
    }
}
