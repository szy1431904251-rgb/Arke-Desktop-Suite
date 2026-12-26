//! rtaskmgr-win32 slot (fused Argus): replaces Task Manager through an IFEO Debugger, launches silently at logon so topbar adopts its taskbar strip, and ships shared rs-du (disk cleaner).
use crate::*;

pub(crate) const TM_KEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";

/// Another replacement's Debugger (Process Explorer's "Replace Task Manager" writes the same value), saved once, put back on uninstall.
pub(crate) const TM_STATE: &str = r"HKLM\SOFTWARE\plugin-launcher\rtaskmgr-win32";

/// Folder where the fused Argus binary is installed.
pub(crate) fn argus_dir() -> PathBuf {
    program_files().join("Argus")
}

/// Shared folder for `rs-du.exe` (used by topbar and legacy quarantine files).
pub(crate) fn tm_dir() -> PathBuf {
    program_files().join("rtaskmgr")
}

/// Ours only: a Debugger set by another program is not this plugin.
pub(crate) fn tm_installed() -> bool {
    argus_dir().join("argus.exe").is_file()
        || reg_str(TM_KEY, "Debugger").is_some_and(|d| d.to_lowercase().contains("argus"))
}

// Image File Execution Options "Debugger": Windows starts our exe instead of taskmgr.exe (the system file stays untouched, so this is fully reversible).
pub(crate) fn tm_install() -> Result<(), String> {
    if let Some(old) = i18n::reg::get_text(TM_KEY, "Debugger")
        .filter(|d| !tm_installed() && !d.to_lowercase().contains("rtaskmgr") && reg_str(TM_STATE, "Debugger").is_none())
    {
        run("reg", &["add", TM_STATE, "/v", "Debugger", "/t", "REG_SZ", "/d", &old, "/f"])?;
    }
    with_payload(&["argus.exe", "rs-du.exe"], |d| {
        let dst = argus_dir().join("argus.exe");
        let _ = run("taskkill", &["/f", "/im", "argus.exe"]);
        let _ = run("taskkill", &["/f", "/im", "rtaskmgr-win32.exe"]);
        fs::create_dir_all(argus_dir()).map_err(|e| e.to_string())?;
        fs::create_dir_all(tm_dir()).map_err(|e| e.to_string())?;
        put(&d.join("argus.exe"), &dst)?;
        put(&d.join("rs-du.exe"), &tm_dir().join("rs-du.exe"))?;
        let _ = fs::remove_file(start_lnk("Task manager"));
        let _ = crate::task::delete("rtaskmgr");
        // Start Menu shortcut so search and topbar's Start panel list Argus.
        soft("Argus Start menu shortcut", shortcut(&start_lnk("Argus"), &dst, ""));
        // Logon task runs Argus silently in the user's session so its taskbar monitor strip can be adopted by WinRust topbar.
        soft("Argus logon task", user_task("Argus", &dst, "--hidden", false, crate::task::When::Logon));
        run("reg", &["add", TM_KEY, "/v", "Debugger", "/t", "REG_SZ", "/d", &format!("\"{}\"", dst.display()), "/f"])?;
        let _ = winrust_common::launch::executable_args(&dst, &["--hidden"]);
        Ok(())
    })
}

pub(crate) fn tm_uninstall() -> Result<(), String> {
    let _ = crate::task::stop("Argus");
    let _ = run("taskkill", &["/f", "/im", "argus.exe"]);
    let _ = run("taskkill", &["/f", "/im", "rtaskmgr-win32.exe"]);
    let _ = fs::remove_file(start_lnk("Argus"));
    let _ = fs::remove_file(start_lnk("Task manager"));
    let _ = crate::task::delete("Argus");
    let _ = crate::task::delete("rtaskmgr");
    // Registry first: with the exe gone, taskmgr.exe would not start at all.
    match i18n::reg::get_text(TM_STATE, "Debugger") {
        Some(old) => run("reg", &["add", TM_KEY, "/v", "Debugger", "/t", "REG_SZ", "/d", &old, "/f"])?,
        None if tm_installed() || reg_str(TM_KEY, "Debugger").is_some_and(|d| d.to_lowercase().contains("rtaskmgr")) => {
            run("reg", &["delete", TM_KEY, "/v", "Debugger", "/f"])?
        }
        None => {}
    }
    let _ = run("reg", &["delete", TM_STATE, "/f"]);
    let _ = run("taskkill", &["/f", "/im", "argus.exe"]);
    let _ = fs::remove_file(argus_dir().join("argus.exe"));
    let _ = fs::remove_dir(argus_dir()); // only succeeds when empty
    cleaner_release(bar_dir().join("topbar.exe").is_file());
    Ok(())
}

/// The drives with files in the disk cleaner's quarantine: it keeps a non-empty list for each drive next to its exe.
fn quarantined() -> Vec<char> {
    ('A'..='Z').filter(|d| fs::metadata(tm_dir().join(format!("quarantine-{d}.tsv"))).is_ok_and(|m| m.len() > 0)).collect()
}

/// The cleaner promises that quarantined files go after 30 days, also when it is not opened again.
/// Spawns once detached so a slow or busy drive never blocks the hourly update check.
pub(crate) fn purge_old_quarantine() {
    let exe = tm_dir().join("rs-du.exe");
    if quarantined().is_empty() || !exe.is_file() {
        return;
    }
    if let Err(e) = Command::new(&exe).arg("--purge-old").creation_flags(0x0800_0000).spawn() {
        log(&format!("quarantine purge spawn: {e}"));
    }
}

/// rs-du (disk cleaner) lives in the task manager folder and is shared by rtaskmgr-win32 and the topbar menu:
/// it goes away only when the other plugin is gone too, and stays while files are in its quarantine: nothing else can bring
/// them back or free their space.
pub(crate) fn cleaner_release(other_installed: bool) {
    let exe = tm_dir().join("rs-du.exe");
    let held = quarantined();
    if !other_installed && held.is_empty() {
        let _ = fs::remove_file(&exe);
    } else if !other_installed {
        let exe = exe.display();
        for d in held {
            WARN.lock().unwrap().push(tf!("в карантине чистильщика остались файлы: \"{exe}\" {d}: --restore вернёт их, --purge удалит", "files are left in the disk cleaner's quarantine: \"{exe}\" {d}: --restore brings them back, --purge deletes them", ar: "تُركت الملفات في حجر منظف القرص: \"{exe}\" {d}: يعيدها --restore، ويحذفها --purge", ja: "ディスク クリーナーの隔離にファイルが残っています: \"{exe}\" {d}: --restore で復元、--purge で削除", pt: "há arquivos na quarentena do limpador de disco: \"{exe}\" {d}: --restore os traz de volta, --purge os exclui", zh: "磁盘清理工具的隔离区中仍有文件：\"{exe}\" {d}: --restore 可恢复，--purge 可删除", es: "quedan archivos en la cuarentena del limpiador de disco: \"{exe}\" {d}: --restore los recupera, --purge los elimina", de: "in der Quarantäne der Datenträgerbereinigung liegen noch Dateien: \"{exe}\" {d}: --restore holt sie zurück, --purge löscht sie", fr: "des fichiers restent dans la quarantaine du nettoyeur de disque : \"{exe}\" {d}: --restore les récupère, --purge les supprime", tr: "disk temizleyicinin karantinasında dosyalar kaldı: \"{exe}\" {d}: --restore geri getirir, --purge siler", tw: "磁碟清理工具的隔離區中仍有檔案：\"{exe}\" {d}: --restore 可還原，--purge 可刪除", ko: "디스크 정리 도구의 격리 폴더에 파일이 남아 있습니다: \"{exe}\" {d}: --restore는 복원, --purge는 삭제", uk: "у карантині очищувача лишилися файли: \"{exe}\" {d}: --restore поверне їх, --purge видалить"));
        }
    }
    let _ = fs::remove_dir(tm_dir()); // only succeeds when empty
}
