# Arke & Argus

**Arke** 是一套面向 Windows 11 x64 的极速、轻量、高颜值原生 Rust 桌面替换套件。  
**Argus**（百眼监控）是第一期核心组件——基于原生 **DirectComposition + Direct2D + Mica** 构建的现代化任务管理器。

> English summary: **Arke** is a modular native Rust Windows 11 desktop replacement suite focused on instant startup, minimal resource usage, and silky 60/120fps Fluent animations over real Mica backdrop. **Argus** is its Phase 1 Task Manager.

## 核心设计理念（不可能三角优先级）

1. **加载最快（第一优先）**：首帧先行渲染，所有进程/性能/启动项/服务均在后台线程异步采集（进程列表使用单次 `NtQuerySystemInformation` 系统调用），冷启动毫秒级出窗；开启托盘常驻后唤醒几乎零延迟。
2. **资源最省（第二优先）**：零 Electron / .NET / WebView，纯 Rust 原生二进制；无动画时自动停止高帧率定时器（空闲 0% GPU），隐藏至托盘时主动调用 `IDXGIDevice3::Trim` 与工作集裁剪。
3. **动画最顺（第三优先）**：基于物理弹簧（Spring）的导航指示条、标签页过渡、开关滑动、虚拟列表平滑滚动、主题深浅色渐变与实时波形插值。

## 工作区结构

```text
Win_Desktop/
├── crates/
│   ├── arke-core/   # 配置、Fluent 双色主题、环形缓冲、数据模型、模糊搜索、中英双语
│   ├── arke-anim/   # 物理弹簧引擎、平滑滚动虚拟化、按需动画时钟
│   ├── arke-sys/    # 可逆回滚日志、单实例秒弹、IFEO 任务管理器接管、开机自启、提权、主题监听
│   └── arke-ui/     # 原生 Win11 Mica 窗口、DirectComposition/Direct2D/DirectWrite 渲染器、托盘
├── apps/
│   └── argus/       # Argus 任务管理器（进程 / 性能 / 启动项 / 服务 / 设置）
├── docs/
│   └── ROADMAP.md   # 四期 Arke 套件演进路线图
└── .github/workflows/build.yml
```

## 使用方式（Argus）

1. 从 GitHub Actions 下载编译好的 `argus.exe`（Windows 11 x64）。
2. 默认**纯绿色便携运行**：双击即开，不修改任何系统设置。如需将配置文件保存在 `argus.exe` 同目录，可在同级创建空文件 `arke.portable`。
3. 如需极致秒弹或替换系统管理器，进入 Argus 内的 **「设置」**：
   - **托盘超轻常驻**：关闭窗口时隐藏到系统托盘并释放显存/内存，再次点击图标或快捷键秒弹。
   - **开机静默启动到托盘**：写入当前用户 `HKCU\...\Run`，随时可关。
   - **接管 `Ctrl+Shift+Esc`**：通过 Windows 官方 `IFEO\taskmgr.exe\Debugger` 重定向，不修改任何系统文件，点击后会请求一次 UAC 授权。
4. **随时一键还原**：所有系统修改都会先幂等写入 `arke-journal.json`，在「设置」中点击 **「一键恢复 Windows 默认设置」**，或通过命令行运行：
   ```powershell
   argus.exe --restore-all
   ```

### 快捷键
| 快捷键 | 功能 |
| :--- | :--- |
| `Ctrl+F` | 聚焦顶部搜索框 |
| `Ctrl+1` ~ `Ctrl+5` | 切换 进程 / 性能 / 启动项 / 服务 / 设置 |
| `↑` / `↓` | 上下选择列表项 |
| `Delete` | 结束当前选中的进程 |
| `Ctrl+C` | 复制选中进程路径或名称 |
| `F5` | 立即刷新数据 |
| `Esc` | 清空搜索或关闭右键菜单 |

## 构建与测试

在 Linux 上运行核心单元测试：
```bash
cargo test -p arke-core -p arke-anim -p arke-sys
```

在 Linux 上交叉编译 Windows x64 GUI 可执行文件（需安装 `mingw-w64` 与 `x86_64-pc-windows-gnu`）：
```bash
cargo build --release --target x86_64-pc-windows-gnu -p argus
```

在 Windows 上原生编译：
```powershell
cargo test --workspace
cargo build --release -p argus
```

## 开源许可
MIT License