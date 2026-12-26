# Arke 桌面替换套件路线图 / Roadmap

Arke 是一套面向 **Windows 11 x64** 的私人原生 Rust 桌面替换套件，设计优先级始终为：

1. **极速加载**：冷启动毫秒级首帧渲染，后台异步采集/索引，热唤醒零延迟。
2. **极低占用**：纯原生 Win32 + DirectComposition / Direct2D，无 Electron、无 .NET、无 WebView；空闲时 0% GPU 动画消耗，托盘隐藏时主动释放显存与工作集。
3. **丝滑动画**：基于物理弹簧（Spring）与 60/120fps 按需重绘，配合 Windows 11 原生 Mica 半透明毛玻璃与圆角。

---

## 第一期：共享底座 + Argus 任务管理器（已完成 · v1.0.0 全面对标 Ray-lea/Argus）
- [x] `arke-core`：配置、主题色板、环形缓冲、进程分组/树/Treemap、7 天黑匣子与 AI 报告生成、表达式计算器、中英本地化
- [x] `arke-anim`：弹簧动画引擎、平滑虚拟滚动、按需动画时钟
- [x] `arke-sys`：可逆回滚日志、单实例唤醒、管理员提权、IFEO 接管、开机自启、主题监听、应用扫描、外壳控制
- [x] `arke-ui`：DirectComposition + Direct2D + DirectWrite 原生 Mica 窗口（支持 Standard/Popup/拖放/全局热键）与动态 GDI 托盘图标
- [x] `argus`：9 大功能页（进程 4 视图+详情面板、性能+SMART、服务、启动+计划任务、连接/端口、7 天卡顿黑匣子、组件+桌面悬浮窗、设置、关于）+ 窗口定位器 + 文件占用解锁 + 进程自动规则

## 第二期：Arke Bar 桌面顶栏（已合入 `feat/arke-bar-preview`）
- [x] `arke-bar`：原生 Windows 11 悬浮顶栏、核心音频与 DDC/CI 亮度、DWM 窗口实时预览、自定义顺序与 `--settings` 设置页
- [x] 与 `arke-search.exe`、`arke-files.exe`、`argus.exe` 无缝联动

## 第三期：Arke Search 全局启动器（已完成）
- [x] `Alt+Space` 毫秒弹出 Mica 无边框悬浮搜索窗
- [x] NTFS `FSCTL_ENUM_USN_DATA`（管理员）与高速 `FindFirstFileExW`（普通权限）双引擎索引
- [x] 即时表达式计算器、开始菜单应用扫描、`kill`/`run` 快捷指令与套件直达

## 第四期：Arke Files 多标签文件管理器 & Arke 控制中心（已完成）
- [x] `arke-files`：多标签 Fluent Mica 浏览、异步高速目录加载、快速访问与驱动器容量、回收站删除、后台 ZIP 压缩/解压、一键终端
- [x] `arke`：统一管理 4 个组件状态与 PID、一键启动常用套件、打开 7 天日志目录、一键恢复 Windows 默认设置

---

## 架构约束
- 每一项修改系统注册表或外壳的行为，都必须先通过 `arke-sys::journal::RollbackJournal` 幂等记录原始值，并提供一键还原。
- 所有 5 个可执行文件均为纯 GUI 子系统，无黑框闪烁；核心逻辑保持平台无关，可在 Linux CI 与 Windows 本地同时运行完整单元测试。
