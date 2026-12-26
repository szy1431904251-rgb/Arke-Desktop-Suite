use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchAction {
    Normal,
    Minimized,
    ApplyIfeo(PathBuf),
    RestoreIfeo,
    RestoreAll,
}

/// Parses command-line arguments while safely ignoring tokens injected by Windows
/// Image File Execution Options (`taskmgr.exe`, full path to `taskmgr.exe`, `/0`, `/4`, etc.).
pub fn parse_args<I, S>(args: I) -> LaunchAction
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let list: Vec<String> = args.into_iter().skip(1).map(Into::into).collect();
    let mut i = 0;
    while i < list.len() {
        let arg = list[i].trim();
        let lower = arg.to_ascii_lowercase();
        match lower.as_str() {
            "--minimized" => return LaunchAction::Minimized,
            "--apply-ifeo" => {
                if let Some(path) = list.get(i + 1) {
                    return LaunchAction::ApplyIfeo(PathBuf::from(path));
                }
            }
            "--restore-ifeo" => return LaunchAction::RestoreIfeo,
            "--restore-all" => return LaunchAction::RestoreAll,
            _ => {
                // Ignore IFEO-injected taskmgr.exe / numeric tab flags like /0, /4, /7
                if lower.ends_with("taskmgr.exe")
                    || (lower.starts_with('/') && lower[1..].chars().all(|c| c.is_ascii_digit()))
                {
                    i += 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    LaunchAction::Normal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_ifeo_injected_taskmgr_arguments() {
        assert_eq!(
            parse_args(["argus.exe", r"C:\Windows\System32\taskmgr.exe", "/0"]),
            LaunchAction::Normal
        );
        assert_eq!(
            parse_args(["argus.exe", "taskmgr.exe", "/7"]),
            LaunchAction::Normal
        );
    }

    #[test]
    fn parses_explicit_flags() {
        assert_eq!(
            parse_args(["argus.exe", "--minimized"]),
            LaunchAction::Minimized
        );
        assert_eq!(
            parse_args(["argus.exe", "--apply-ifeo", r"C:\Tools\argus.exe"]),
            LaunchAction::ApplyIfeo(PathBuf::from(r"C:\Tools\argus.exe"))
        );
        assert_eq!(
            parse_args(["argus.exe", "--restore-ifeo"]),
            LaunchAction::RestoreIfeo
        );
        assert_eq!(
            parse_args(["argus.exe", "--restore-all"]),
            LaunchAction::RestoreAll
        );
    }
}
