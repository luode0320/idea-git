//! Windows taskbar pins keep their own copy of the launch path and AppUserModelID.
//! The 0.1.68 rename changed both (`openidea.exe` / `ai.l0ng.openidea` →
//! `gitidea.exe` / `ai.l0ng.gitidea`), so pins made before the rename kept
//! pointing at the removed binary and the taskbar fell back to the generic
//! document icon. Rewrite those legacy pins once at startup so they open and
//! group with the renamed build again.

use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;

/// AppUserModelID of the renamed production build; dev worktrees use another id.
#[cfg(any(windows, test))]
const CURRENT_APP_ID: &str = "ai.l0ng.gitidea";
/// AppUserModelID the pre-rename release wrote to its shortcuts and windows.
#[cfg(any(windows, test))]
const LEGACY_APP_ID: &str = "ai.l0ng.openidea";
/// Main binary name of the pre-rename release.
#[cfg(any(windows, test))]
const LEGACY_BINARY: &str = "openidea.exe";

#[cfg(windows)]
fn pinned_taskbar_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Internet Explorer")
            .join("Quick Launch")
            .join("User Pinned")
            .join("TaskBar"),
    )
}

/// Whether a pin belongs to the pre-rename release that this build replaces.
#[cfg(any(windows, test))]
fn is_legacy_pin(app_id: &str, target: &Path, stored_app_id: Option<&str>) -> bool {
    if app_id != CURRENT_APP_ID {
        return false;
    }
    if stored_app_id == Some(LEGACY_APP_ID) {
        return true;
    }
    stored_app_id.is_none() && target.file_name().is_some_and(|name| name.eq_ignore_ascii_case(LEGACY_BINARY))
}

/// Rewrites taskbar pins left by the pre-rename release to this executable.
#[cfg(windows)]
pub fn migrate_legacy_pins(app_id: &str) {
    if app_id != CURRENT_APP_ID {
        return;
    }
    let Some(dir) = pinned_taskbar_dir() else { return };
    let Ok(exe) = std::env::current_exe() else { return };
    let app_id = app_id.to_owned();
    let worker = std::thread::Builder::new().name("gitidea-taskbar-pins".into()).spawn(move || {
        let com = ComGuard::new();
        match repair_dir(&dir, &app_id, &exe) {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, "migrated legacy taskbar pinned shortcuts"),
            Err(error) => tracing::warn!(%error, "cannot migrate legacy taskbar pinned shortcuts"),
        }
        drop(com);
    });
    match worker {
        Ok(handle) => {
            if handle.join().is_err() {
                tracing::warn!("taskbar pin migration panicked");
            }
        }
        Err(error) => tracing::warn!(%error, "cannot start taskbar pin migration"),
    }
}

#[cfg(windows)]
fn repair_dir(dir: &Path, app_id: &str, exe: &Path) -> std::io::Result<usize> {
    let mut repaired = 0;
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk")) {
            continue;
        }
        match repair_pin(&path, app_id, exe) {
            Ok(true) => repaired += 1,
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, path = %path.display(), "cannot inspect taskbar pin"),
        }
    }
    Ok(repaired)
}

#[cfg(windows)]
fn repair_pin(lnk: &Path, app_id: &str, exe: &Path) -> windows::core::Result<bool> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READWRITE, STGM_SHARE_DENY_NONE,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
    let file: IPersistFile = link.cast()?;
    unsafe { file.Load(&HSTRING::from(lnk.to_string_lossy().as_ref()), STGM_READWRITE | STGM_SHARE_DENY_NONE)? };
    let mut path_buf = [0u16; 32768];
    unsafe { link.GetPath(&mut path_buf, std::ptr::null_mut(), 0)? };
    let target = utf16_string(&path_buf);
    let store: IPropertyStore = link.cast()?;
    let stored = match unsafe { store.GetValue(&PKEY_AppUserModel_ID) } {
        Ok(mut value) => {
            let text = prop_variant_string(&value);
            let _ = unsafe { PropVariantClear(&mut value) };
            text
        }
        Err(_) => None,
    };
    if !is_legacy_pin(app_id, Path::new(&target), stored.as_deref()) {
        return Ok(false);
    }

    let exe_wide = HSTRING::from(exe.to_string_lossy().as_ref());
    unsafe { link.SetPath(&exe_wide)? };
    if let Some(parent) = exe.parent() {
        unsafe { link.SetWorkingDirectory(&HSTRING::from(parent.to_string_lossy().as_ref()))? };
    }
    unsafe { link.SetIconLocation(&exe_wide, 0)? };
    let mut app_id_value = PROPVARIANT::from(app_id);
    let result = (|| -> windows::core::Result<()> {
        unsafe {
            store.SetValue(&PKEY_AppUserModel_ID, &app_id_value)?;
            store.Commit()?;
            file.Save(&HSTRING::from(lnk.to_string_lossy().as_ref()), true)?;
        }
        Ok(())
    })();
    let _ = unsafe { PropVariantClear(&mut app_id_value) };
    result?;
    notify_shell(lnk);
    Ok(true)
}

#[cfg(windows)]
fn prop_variant_string(value: &windows::Win32::System::Com::StructuredStorage::PROPVARIANT) -> Option<String> {
    use windows::Win32::System::Com::StructuredStorage::PropVariantToString;
    let mut buf = [0u16; 512];
    unsafe { PropVariantToString(value as *const _, &mut buf) }.ok()?;
    let text = utf16_string(&buf);
    (!text.is_empty()).then_some(text)
}

#[cfg(windows)]
fn utf16_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(windows)]
fn notify_shell(lnk: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify};
    let wide: Vec<u16> = lnk.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(wide.as_ptr().cast()), None);
    }
}

#[cfg(windows)]
struct ComGuard {
    uninitialize: bool,
}

#[cfg(windows)]
impl ComGuard {
    fn new() -> Self {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self { uninitialize: result.0 >= 0 }
    }
}

#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninitialize {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pins_of_the_rename_release_are_migrated() {
        assert!(is_legacy_pin(CURRENT_APP_ID, Path::new(r"D:\gitidea\openidea.exe"), Some(LEGACY_APP_ID)));
        assert!(is_legacy_pin(CURRENT_APP_ID, Path::new(r"C:\Program Files\GitIDEA\gitidea.exe"), Some(LEGACY_APP_ID)));
        assert!(is_legacy_pin(CURRENT_APP_ID, Path::new(r"D:\gitidea\openidea.exe"), None));
        assert!(!is_legacy_pin(CURRENT_APP_ID, Path::new(r"D:\gitidea\gitidea.exe"), None));
        assert!(!is_legacy_pin(CURRENT_APP_ID, Path::new(r"D:\gitidea\openidea.exe"), Some(CURRENT_APP_ID)));
        assert!(!is_legacy_pin(
            "ai.l0ng.gitidea.dev.w158e9c5954b7bf64",
            Path::new(r"D:\gitidea\openidea.exe"),
            Some(LEGACY_APP_ID)
        ));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    fn write_pin(path: &Path, target: &str, app_id: &str) {
        let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap() };
        unsafe {
            link.SetPath(&HSTRING::from(target)).unwrap();
            link.SetIconLocation(&HSTRING::from(target), 0).unwrap();
        }
        let store: IPropertyStore = link.cast().unwrap();
        let mut value = PROPVARIANT::from(app_id);
        unsafe {
            store.SetValue(&PKEY_AppUserModel_ID, &value).unwrap();
            store.Commit().unwrap();
            let file: IPersistFile = link.cast().unwrap();
            file.Save(&HSTRING::from(path.to_string_lossy().as_ref()), true).unwrap();
            let _ = PropVariantClear(&mut value);
        }
    }

    fn read_pin(path: &Path) -> (String, String, String) {
        let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap() };
        let file: IPersistFile = link.cast().unwrap();
        unsafe {
            file.Load(&HSTRING::from(path.to_string_lossy().as_ref()), windows::Win32::System::Com::STGM_READ).unwrap()
        };
        let mut target_buf = [0u16; 1024];
        unsafe { link.GetPath(&mut target_buf, std::ptr::null_mut(), 0).unwrap() };
        let mut icon_buf = [0u16; 1024];
        let mut icon_index = 0i32;
        unsafe { link.GetIconLocation(&mut icon_buf, &mut icon_index).unwrap() };
        let store: IPropertyStore = link.cast().unwrap();
        let mut value = unsafe { store.GetValue(&PKEY_AppUserModel_ID).unwrap() };
        let app_id = prop_variant_string(&value).unwrap_or_default();
        unsafe {
            let _ = PropVariantClear(&mut value);
        }
        (utf16_string(&target_buf), app_id, format!("{},{}", utf16_string(&icon_buf), icon_index))
    }

    #[test]
    fn rewrites_a_legacy_pin_and_leaves_other_pins_alone() {
        let _com = ComGuard::new();
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("GitIDEA.lnk");
        let current = dir.path().join("Other.lnk");
        write_pin(&legacy, r"D:\gitidea\openidea.exe", LEGACY_APP_ID);
        write_pin(&current, r"D:\other\app.exe", "other.app");

        let exe = Path::new(r"D:\gitidea\gitidea.exe");
        assert_eq!(repair_dir(dir.path(), CURRENT_APP_ID, exe).unwrap(), 1);

        let (target, app_id, icon) = read_pin(&legacy);
        assert_eq!(target, r"D:\gitidea\gitidea.exe");
        assert_eq!(app_id, CURRENT_APP_ID);
        assert_eq!(icon, r"D:\gitidea\gitidea.exe,0");
        let (other_target, other_app_id, _) = read_pin(&current);
        assert_eq!(other_target, r"D:\other\app.exe");
        assert_eq!(other_app_id, "other.app");
    }

    #[test]
    fn dev_builds_do_not_touch_production_pins() {
        let _com = ComGuard::new();
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("GitIDEA.lnk");
        write_pin(&legacy, r"D:\gitidea\openidea.exe", LEGACY_APP_ID);

        let exe = Path::new(r"D:\dev\gitidea.exe");
        assert_eq!(repair_dir(dir.path(), "ai.l0ng.gitidea.dev.w158e9c5954b7bf64", exe).unwrap(), 0);
        let (target, app_id, _) = read_pin(&legacy);
        assert_eq!(target, r"D:\gitidea\openidea.exe");
        assert_eq!(app_id, LEGACY_APP_ID);
    }
}
