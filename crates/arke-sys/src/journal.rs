use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OriginalValue {
    Absent,
    RegSz(String),
    RegDword(u32),
    RegBinary(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub module: String,
    pub key_path: String,
    pub value_name: String,
    pub original: OriginalValue,
    pub timestamp_unix: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollbackJournal {
    pub entries: Vec<JournalEntry>,
}

impl RollbackJournal {
    pub fn load(path: &Path) -> Self {
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let data = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, data)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn find(&self, key_path: &str, value_name: &str) -> Option<&JournalEntry> {
        self.entries
            .iter()
            .find(|e| e.key_path.eq_ignore_ascii_case(key_path) && e.value_name.eq_ignore_ascii_case(value_name))
    }

    /// Idempotently records an original system value.
    /// NEVER overwrites an already-recorded entry so repeated toggles cannot lose the true original.
    pub fn record_if_absent(
        &mut self,
        module: impl Into<String>,
        key_path: impl Into<String>,
        value_name: impl Into<String>,
        original: OriginalValue,
    ) -> bool {
        let kp = key_path.into();
        let vn = value_name.into();
        if self.find(&kp, &vn).is_some() {
            return false;
        }
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.entries.push(JournalEntry {
            module: module.into(),
            key_path: kp,
            value_name: vn,
            original,
            timestamp_unix: ts,
        });
        true
    }

    pub fn remove_entry(&mut self, key_path: &str, value_name: &str) -> Option<JournalEntry> {
        let idx = self.entries.iter().position(|e| {
            e.key_path.eq_ignore_ascii_case(key_path) && e.value_name.eq_ignore_ascii_case(value_name)
        })?;
        Some(self.entries.remove(idx))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_journal(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("arke_journal_{label}_{nanos}_{}.json", std::process::id()))
    }

    #[test]
    fn record_is_idempotent_and_case_insensitive() {
        let mut j = RollbackJournal::default();
        assert!(j.record_if_absent(
            "argus",
            r"HKLM\SOFTWARE\Test",
            "Debugger",
            OriginalValue::Absent
        ));
        // Second call with different casing and value MUST NOT overwrite the original
        assert!(!j.record_if_absent(
            "argus",
            r"hklm\software\test",
            "debugger",
            OriginalValue::RegSz("argus.exe".into())
        ));
        assert_eq!(j.len(), 1);
        assert_eq!(
            j.find(r"HKLM\SOFTWARE\Test", "Debugger").unwrap().original,
            OriginalValue::Absent
        );

        let removed = j.remove_entry(r"hklm\software\test", "DEBUGGER");
        assert!(removed.is_some());
        assert!(j.is_empty());
    }

    #[test]
    fn journal_atomic_round_trip() {
        let path = temp_journal("rt");
        let mut j = RollbackJournal::default();
        j.record_if_absent(
            "argus",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "ArkeArgus",
            OriginalValue::RegSz(r"C:\Old\tool.exe".into()),
        );
        j.save(&path).unwrap();

        let loaded = RollbackJournal::load(&path);
        assert_eq!(loaded, j);
        let _ = fs::remove_file(&path);
    }
}
