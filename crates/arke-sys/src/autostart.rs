use crate::journal::{OriginalValue, RollbackJournal};
use crate::taskmgr_hook::{read_value, write_value};
use std::path::Path;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_JOURNAL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "ArkeArgus";

pub fn is_autostart_enabled() -> bool {
    matches!(
        read_value(HKEY_CURRENT_USER, RUN_KEY_PATH, VALUE_NAME),
        Ok(OriginalValue::RegSz(s)) if !s.trim().is_empty()
    )
}

pub fn set_autostart(
    enabled: bool,
    exe_path: &Path,
    minimized: bool,
    journal_path: &Path,
) -> Result<(), String> {
    let mut journal = RollbackJournal::load(journal_path);
    if enabled {
        let original = read_value(HKEY_CURRENT_USER, RUN_KEY_PATH, VALUE_NAME)?;
        journal.record_if_absent("argus", RUN_JOURNAL_KEY, VALUE_NAME, original);
        let _ = journal.save(journal_path);

        let cmd = if minimized {
            format!("\"{}\" --minimized", exe_path.display())
        } else {
            format!("\"{}\"", exe_path.display())
        };
        write_value(
            HKEY_CURRENT_USER,
            RUN_KEY_PATH,
            VALUE_NAME,
            &OriginalValue::RegSz(cmd),
        )
    } else {
        let restore = journal
            .find(RUN_JOURNAL_KEY, VALUE_NAME)
            .map(|e| e.original.clone())
            .unwrap_or(OriginalValue::Absent);
        write_value(HKEY_CURRENT_USER, RUN_KEY_PATH, VALUE_NAME, &restore)?;
        journal.remove_entry(RUN_JOURNAL_KEY, VALUE_NAME);
        let _ = journal.save(journal_path);
        Ok(())
    }
}
