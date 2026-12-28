# Arke Desktop Suite

A customized desktop suite that integrates **[HuhDept/WinRust](https://github.com/HuhDept/WinRust)** and a tailored **[Ray-lea/Argus](https://github.com/Ray-lea/Argus)** task manager into a **single Windows x64 executable** (`Arke-Desktop-Suite-win-x64.exe`).

> This is a personal customized build. Historical `v1.0.0` prototype commits are kept in the original archive.

## Key Changes

- **Single-file delivery**: Embeds the customized `argus.exe` and the WinRust component suite (`topbar`, `rust-search`, `rust-explorer`, `rs-du`, `wiztree`, `photoview`, etc.) into one `plugin-launcher` executable.
- **Argus as the Task Manager replacement**: Replaces the `rtaskmgr-win32` install slot with `C:\Program Files\Argus\argus.exe`, handles `Ctrl+Shift+Esc` / `taskmgr.exe` via `IFEO\taskmgr.exe\Debugger`, and starts silently on login (`--hidden`) so WinRust `topbar` can host the `ArgusTaskbarMonitor` strip natively.
- **New Taskbar Themes & Visual Polish**:
  - **Bento Capsules (`bento`)**: Three independent floating rounded pill capsules (left controls, center apps, right tray/system/clock) with true transparent gaps, smoked charcoal-blue glass, and a muted sage-green accent (`#8EAE8E`).
  - **Alabaster Frosted (`alabaster`)**: Soft warm-white frosted mica surface with a refined slate-blue accent (`#4E6C8C`).
  - **Cleaner Taskbar**: Removes the Restart, Hibernate, and Shut down buttons from the taskbar (all power actions remain available in the Start menu).
  - **Sharper Colored Tray Icons**: Switches unadapted colored icons from GDI `DrawIconEx` to high-quality GDI+ bicubic scaling (`InterpolationModeHighQualityBicubic` + `PixelOffsetModeHighQuality`).
- **7-day rolling lag journal + one-click AI diagnostic report**:
  - Changes Argus default history retention from `30` days to **`7` days**.
  - Adds **`⚡ Mark Lag`** (logs current CPU/RAM/handles/threads and top 5 processes to `arke-lag-marks.jsonl`, auto-pruned after 7 days) and **`📦 Export AI Report`** (writes a text report to the Desktop and reveals it in Explorer).
  - Supports headless CLI export: `argus.exe --export-ai-report`.
- **Upstream auto-updates disabled**: Disables background update checks and scheduled task overrides against upstream repositories so custom builds are not overwritten.

## Download & Usage

Download from this repository's GitHub Releases (or the latest successful GitHub Actions workflow artifact):
- **`Arke-Desktop-Suite-win-x64.exe`**: All-in-one installer/launcher (recommended).
- **`argus.exe`**: Standalone customized Argus task manager (optional).

### Common Commands

1. **15-minute non-destructive taskbar trial (no registry or startup changes)**
   ```powershell
   .\Arke-Desktop-Suite-win-x64.exe try
   ```
   Stops early on prompt or restores the native Windows taskbar automatically when time expires.
2. **Install / Manage**
   Double-click `Arke-Desktop-Suite-win-x64.exe` and select the components you want:
   - **Argus Task Manager** (replaces Task Manager and integrates with the taskbar monitor strip)
   - **Taskbar (`topbar`)**, **File Search (`rust-search`)**, **File Explorer (`rust-explorer`)**, and more
3. **Export a 7-day AI diagnostic report**
   - GUI: Open Argus → **History** → click `⚡ Mark Lag` (when stutter occurs) or `📦 Export AI Report`.
   - CLI:
     ```powershell
     & "$env:ProgramFiles\Argus\argus.exe" --export-ai-report
     ```
4. **Uninstall & restore defaults**
   ```powershell
   .\Arke-Desktop-Suite-win-x64.exe rollback
   ```
   Or uncheck components in the installer GUI to restore default `taskmgr.exe`, taskbar, search, and explorer behavior.

## Repository Structure

- `winrust/` — Customized `HuhDept/WinRust` source (`payload.txt` points to `../argus/target/release/argus.exe`)
- `argus/` — Customized `Ray-lea/Argus` source (includes `crates/argus-core/src/ai_report.rs`)
- `scripts/build-suite.ps1` — One-click local Windows build script
- `.github/workflows/build.yml` — Three-stage Windows x64 MSVC build and release workflow

## Local Build (Windows x64 MSVC)

Requires Rust (`argus/.rust-version` specifies `1.101.0`) and Visual Studio C++ Build Tools (`link.exe`):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-suite.ps1
```

Build outputs are placed in the repository root:
- `Arke-Desktop-Suite-win-x64.exe`
- `argus.exe`

## Upstream Credits & License

The root repository and combined release artifact (`Arke-Desktop-Suite-win-x64.exe`) are distributed under the **[GNU Affero General Public License v3.0 (AGPL-3.0)](LICENSE)**:

- **[HuhDept/WinRust](https://github.com/HuhDept/WinRust)** (`winrust/`) — retains its original `MIT OR Apache-2.0` dual license (see `winrust/LICENSE-MIT` and `winrust/LICENSE-APACHE`).
- **[Ray-lea/Argus](https://github.com/Ray-lea/Argus)** (`argus/`) — retains its original `AGPL-3.0-or-later` license and third-party notices (see `argus/LICENSE` and `argus/THIRD-PARTY-NOTICES.txt`).

Modifications relative to upstream projects are summarized in **Key Changes** above and in the Git commit history.

## Disclaimer

This project is a personal learning and customization build created with the assistance of **AI coding tools**, combining and modifying the open-source projects listed above.

If any content in this repository (code, icons, assets, or documentation) is missing proper attribution or infringes upon your rights, please contact the author and it will be **promptly removed or properly credited** upon verification:

- **Email**: `356269185+szy1431904251-rgb@users.noreply.github.com`
- **GitHub Issues**: https://github.com/szy1431904251-rgb/Arke-Desktop-Suite/issues
