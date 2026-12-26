pub mod cli;
pub mod journal;

#[cfg(windows)]
pub mod apps_scan;
#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod privilege;
#[cfg(windows)]
pub mod shell_ctl;
#[cfg(windows)]
pub mod single_instance;
#[cfg(windows)]
pub mod taskmgr_hook;
#[cfg(windows)]
pub mod theme_watch;

pub use cli::{LaunchAction, parse_args};
pub use journal::{JournalEntry, OriginalValue, RollbackJournal};
