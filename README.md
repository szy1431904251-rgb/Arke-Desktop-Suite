# Arke Desktop Suite & Argus (`v1.0.0`)

**Arke** 是一套面向 Windows 11 x64 的极速、轻量、高颜值原生 Rust 桌面替换套件。  
`v1.0.0` 已将四期全部能力一次集成，并完整保留了第二期 **`Arke Bar`**（`feat/arke-bar-preview`）的全部功能与提交记录：

- **`argus.exe`（Argus 任务管理器）**：深度对标 **`Ray-lea/Argus`** 的 **9 大功能页** + **7 天滚动系统卡顿黑匣子与 AI 排障报告导出**。
- **`arke-bar.exe`（Arke Bar 桌面顶栏）**：原生 Windows 11 悬浮顶栏（核心音频/亮度/媒体/DWM 实时窗口预览/一键联动 Search、Files 与 Argus）。
- **`arke-search.exe`（Arke Search 全局启动器）**：`Alt+Space` 毫秒弹出，内置即时表达式计算器、应用启动、`USN`/`FindFirstFileExW` 双引擎文件秒搜与 `kill` / `run` 快捷指令。
- **`arke-files.exe`（Arke Files 多标签文件管理器）**：Fluent Mica 多标签浏览、异步目录加载、快捷访问、回收站删除、后台 ZIP 压缩/解压与一键终端。
- **`arke.exe`（Arke 桌面套件控制中心）**：实时监测 4 个组件运行状态与 PID、一键启动常用套件、打开 7 天日志目录、一键恢复 Windows 默认设置。

## 核心设计理念（不可能三角优先级）

1. **加载最快（第一优先）**：首帧先行渲染，所有采集/索引/SMART/TCP/ZIP/日志刷盘全部置于后台线程，零 UI 阻塞。
2. **资源最省（第二优先）**：零 Electron / .NET / WebView，纯 Rust 原生二进制；无动画时自动停止高帧率定时器（空闲 0% GPU），隐藏至托盘时主动调用 `IDXGIDevice3::Trim` 与工作集裁剪。
3. **动画最顺（第三优先）**：基于物理弹簧（Spring）的导航指示条、平滑滚动虚拟列表、开关动画、主题深浅色渐变与实时波形插值。

## 工作区结构

```text
Win_Desktop/
├── crates/
│   ├── arke-core/   # 配置、Fluent 主题、环形缓冲、进程分组/树/Treemap、7天黑匣子、计算器、模型
│   ├── arke-anim/   # 物理弹簧引擎、平滑滚动虚拟化、按需动画时钟
│   ├── arke-sys/    # 可逆回滚日志、单实例秒弹、IFEO、自启、提权、主题监听、应用扫描、外壳控制
│   └── arke-ui/     # 原生 Win11 Mica 窗口（Standard/Popup/拖放/热键）、Direct2D/DComp 渲染、动态托盘
├── apps/
│   ├── argus/       # 9 页 Argus 任务管理器 + 独立悬浮监控小组件 (228×66)
│   ├── arke-bar/    # Arke Bar 桌面悬浮顶栏（完整合入第 2 阶段成果）
│   ├── arke-search/ # Alt+Space 全局启动器与文件秒搜
│   ├── arke-files/  # 多标签 Mica 文件管理器 + ZIP
│   └── arke/        # Arke 套件控制中心
├── docs/
│   └── ROADMAP.md
└── .github/workflows/build.yml
```

## Argus 9 大页面一览

| 快捷键 | 页面 | 核心能力 |
| :--- | :--- | :--- |
| `Ctrl+1` | 进程 | 顶部 5 卡实时概况带、4 视图（按应用/进程树/列表/分布 Treemap）、右侧详情面板（实时小曲线+模块扫描）、`仅看关注`/`隐藏系统`、多选、右键菜单、优先级/亲和/效能/转储、进程自动规则 |
| `Ctrl+2` | 性能 | CPU（总体/每核心）、内存（组成条+硬缺页/s）、磁盘（活动曲线 + **SMART 硬件健康**）、网络（MB/s + Mbps）、GPU、电源/电池状态 |
| `Ctrl+3` | 服务 | 启停/重启、启动类型切换（自动/手动/禁用）、删除、双击跳转所属 PID |
| `Ctrl+4` | 启动 | 全部/注册表/启动目录/计划任务筛选、`已失效` 徽章、动画开关、可逆备份删除 |
| `Ctrl+5` | 连接 | TCP/UDP 列表与按应用分组、隐藏系统/空归属、端口/IP 搜索、IPv4 断开、双击跳转 PID |
| `Ctrl+6` | 历史 | **7 天滚动循环黑匣子**（单日上限 8 MB）、缺口阴影曲线、点击任意时刻回看 Top 5 占用进程、9 类异常自动捕抓、`⚡ 标记刚才卡顿`、`📦 一键导出 AI 排障报告` |
| `Ctrl+7` | 组件 | 动态托盘图标（静态/实时走势条/5×5 点阵/百分比数字）、CPU 警报色阈、后台采样周期、独立桌面悬浮窗（`228×66` Mica）、全局热键开关 |
| `Ctrl+8` | 设置 | 主题、材质（Mica/MicaAlt/Acrylic/Solid）、语言、导航栏布局（顶部默认/左侧可折叠）、概况带模式、二次确认、开机自启、IFEO `Ctrl+Shift+Esc`、一键恢复默认 |
| `Ctrl+9` | 关于 | 版本与权限状态、首帧/内存指标、日志目录、复制诊断摘要、快速启动其他套件组件 |

另附：**`⊕` 窗口取色定位进程**、**拖入文件检测占用与解除锁定（Restart Manager）**、**`Ctrl+N` 运行新任务**、**`Ctrl` 按住冻结排序**、**`Ctrl+Alt+Esc` 全局呼出/隐藏**。

## 安全与一键还原

- 默认**纯绿色便携运行**：解压 `Arke-Suite-win-x64.zip` 即可使用；如需同目录保存配置，可在旁新建空文件 `arke.portable`。
- 所有注册表/外壳修改均幂等写入 `arke-journal.json`，随时可在 Argus「设置」、`arke.exe` 控制中心或命令行执行还原：
  ```powershell
  argus.exe --restore-all
  ```

## 构建与测试

```bash
# Linux 运行平台无关单元测试（含 arke-bar）
cargo test -p arke-core -p arke-anim -p arke-sys -p arke-bar

# Linux 交叉编译全部 5 个 Windows x64 GUI 可执行文件
cargo build --release --target x86_64-pc-windows-gnu --workspace
```

```powershell
# Windows 原生编译与测试
cargo test --workspace
cargo build --release --workspace
```

## 开源许可
MIT License