# Arke Desktop Suite v2.0.0

将 **[HuhDept/WinRust](https://github.com/HuhDept/WinRust)** 桌面全家桶与定制版 **[Ray-lea/Argus](https://github.com/Ray-lea/Argus)** 任务管理器直接源码融合为**单个 Windows x64 可执行文件**（`Arke-Desktop-Suite-win-x64.exe`）。

> 本仓库为私人定制版，历史 `v1.0.0` 自研原型保留在 Git 标签 `v1.0.0` 中。

## 核心改动

- **统一单文件交付**：通过 WinRust 的单文件 `plugin-launcher` 内嵌定制版 `argus.exe` 与全套 WinRust 组件（`topbar`、`rust-search`、`rust-explorer`、`rs-du`、`wiztree`、`photoview` 等），不再拆成多个独立程序。
- **Argus 替代原任务管理器**：`rtaskmgr-win32` 安装槽位改为部署 `C:\Program Files\Argus\argus.exe`，通过 `IFEO\taskmgr.exe\Debugger` 接管 `Ctrl+Shift+Esc` / `taskmgr.exe`，并配置登录静默启动（`--hidden`）供 WinRust `topbar` 原生接管 `ArgusTaskbarMonitor` 任务栏监控条。
- **7 天滚动卡顿日记 + 一键 AI 排障报告**：
  - Argus 历史记录默认保留策略从 `30` 天改为 **`7` 天**滚动覆盖。
  - 历史页面工具栏新增 **`⚡ 标记卡顿`**（记录当前 CPU/内存/句柄/线程及 Top 5 进程到 `arke-lag-marks.jsonl`，自动裁剪超 7 天记录）和 **`📦 导出 AI 报告`**（导出到桌面 `Arke-AI-排障报告-YYYYMMDD-HHMMSS.txt` 并在资源管理器中选中）。
  - 支持无界面命令行导出：`argus.exe --export-ai-report`。
- **禁用上游自动更新**：已关闭 WinRust 与 Argus 对上游仓库的后台自动检查与计划任务覆盖，防止私人定制版被上游版本覆盖。

## 下载与使用

前往本仓库 GitHub Releases 下载：
- **`Arke-Desktop-Suite-win-x64.exe`**：一体化单文件安装/启动器（推荐）。
- **`argus.exe`**：独立定制版 Argus 任务管理器（可选）。

### 常用操作

1. **15 分钟无痕试用任务栏（不写注册表、不改启动项）**
   ```powershell
   .\Arke-Desktop-Suite-win-x64.exe try
   ```
   按提示提前结束或到时自动关闭并恢复 Windows 原生任务栏。
2. **安装 / 管理**
   双击运行 `Arke-Desktop-Suite-win-x64.exe`，在界面中按需勾选安装：
   - **Argus 任务管理器**（替代系统任务管理器并联动任务栏监控条）
   - **任务栏 (`topbar`)**、**文件搜索 (`rust-search`)**、**资源管理器 (`rust-explorer`)** 等
3. **导出 7 天卡顿 AI 排障报告**
   - 界面方式：打开 Argus →「历史」页顶部点击 `⚡ 标记卡顿`（卡顿时）或 `📦 导出 AI 报告`。
   - 命令行方式：
     ```powershell
     & "$env:ProgramFiles\Argus\argus.exe" --export-ai-report
     ```
4. **一键卸载并恢复系统默认**
   ```powershell
   .\Arke-Desktop-Suite-win-x64.exe rollback
   ```
   或在图形界面中取消安装对应组件；会恢复 `taskmgr.exe`、任务栏、搜索与资源管理器默认状态。

## 目录结构

- `winrust/` — 定制版 `HuhDept/WinRust` 源码（`payload.txt` 已指向 `../argus/target/release/argus.exe`）
- `argus/` — 定制版 `Ray-lea/Argus` 源码（新增 `crates/argus-core/src/ai_report.rs`）
- `scripts/build-suite.ps1` — Windows 本地一键构建脚本
- `.github/workflows/build.yml` — 三阶段 Windows x64 MSVC 构建与 Release 自动发布流水线

## 本地构建（Windows x64 MSVC）

需要 Rust 工具链（`argus/.rust-version` 要求 `1.101.0`）与 Visual Studio C++ Build Tools（`link.exe`）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-suite.ps1
```

产物将输出到仓库根目录：
- `Arke-Desktop-Suite-win-x64.exe`
- `argus.exe`

## 上游致谢与开源协议

本仓库根目录与整合发布产物（`Arke-Desktop-Suite-win-x64.exe`）整体遵循 **[GNU Affero General Public License v3.0 (AGPL-3.0)](LICENSE)**：

- **[HuhDept/WinRust](https://github.com/HuhDept/WinRust)**（`winrust/`）— 保留原 `MIT OR Apache-2.0` 双协议（见 `winrust/LICENSE-MIT` 与 `winrust/LICENSE-APACHE`）
- **[Ray-lea/Argus](https://github.com/Ray-lea/Argus)**（`argus/`）— 保留原 `AGPL-3.0-or-later` 协议与第三方声明（见 `argus/LICENSE` 与 `argus/THIRD-PARTY-NOTICES.txt`）

相对上游的定制改动已在上方「核心改动」及 Git 提交历史中列明。

## 免责声明（Disclaimer）

本项目为个人借助 **AI 编程助手** 协作完成的学习与定制作品，代码中融合了上述开源项目的源码及部分定制修改。

如本仓库中任何内容（代码、图标、资源或文档）存在署名遗漏或涉嫌侵权，请通过以下方式联系作者，我会在核实后第一时间**删除相关内容或补全引用与署名**：

- **联系邮箱**：`356269185+szy1431904251-rgb@users.noreply.github.com`
- **GitHub Issue**：https://github.com/szy1431904251-rgb/Arke-Desktop-Suite/issues
