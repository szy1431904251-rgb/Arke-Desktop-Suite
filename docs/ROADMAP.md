# Arke 桌面替换套件路线图 / Roadmap

Arke 是一套面向 **Windows 11 x64** 的私人原生 Rust 桌面替换套件，设计优先级始终为：

1. **极速加载**：冷启动毫秒级首帧渲染，后台异步采集，热唤醒零延迟。
2. **极低占用**：纯原生 Win32 + DirectComposition / Direct2D，无 Electron、无 .NET、无 WebView；空闲时 0% GPU 动画消耗，托盘隐藏时主动释放显存与工作集。
3. **丝滑动画**：基于物理弹簧（Spring）与 60/120fps 按需重绘，配合 Windows 11 原生 Mica 半透明毛玻璃与圆角。

---

## 第一期（当前阶段）：共享底座 + Argus 任务管理器
- [x] `arke-core`：配置、主题色板、无分配环形缓冲、格式化工具、数据模型与中英本地化
- [x] `arke-anim`：弹簧动画引擎、平滑虚拟滚动、按需动画时钟
- [x] `arke-sys`：可逆回滚日志（Rollback Journal）、单实例唤醒、管理员提权、IFEO 任务管理器接管、开机自启、系统主题监听
- [x] `arke-ui`：DirectComposition + Direct2D + DirectWrite 原生 Mica 渲染窗口与托盘封装
- [x] `argus`：进程秒搜/强杀/挂起/效能模式、CPU/内存/GPU/磁盘/网络实时波形、开机启动项开关、系统服务启停、安全一键还原

## 第二期：Arke Bar（任务栏 + 开始菜单 + 快捷控制中心）
- 替换卡顿的 Windows 11 任务栏与托盘弹窗
- 多显示器支持、分组窗口预览、流畅图标排序动画
- 轻量开始菜单与音量/亮度/网络快捷面板
- 复刻安全机制：崩溃自动恢复或一键退回 `explorer.exe`

## 第三期：Arke Search（全局秒搜启动器）
- 快捷键（如 `Alt+Space`）毫秒级弹出
- 基于 NTFS USN / MFT 索引的全盘文件秒搜
- 应用启动、进程快杀与内置即时计算器

## 第四期：Arke Files（多标签页文件管理器）
- 替代卡顿的 Windows 资源管理器
- 多标签页、分栏、秒开大目录与异步缩略图
- 与 Arke Search / Argus 无缝联动

---

## 架构约束
- 每一项修改系统注册表或外壳的行为，都必须先通过 `arke-sys::journal::RollbackJournal` 幂等记录原始值，并提供一键还原。
- 核心数据结构、动画算法与回滚日志保持平台无关，可在 Linux CI 与 Windows 本地同时运行完整单元测试。
