# Outspike — Windows 平台完整适配计划与工程执行规格说明书

> **文档版本**：v1.1.0（基于仓库当前 `HEAD` 及 `gpui-kit 1.0.0` / `gpui 0.3.0` / `gpui_platform_windows 0.3.0` / `gpui-component 1.0.0` / `keyring 3.6.3` / `aws-lc-sys 0.48.0` 源码逐行核验并完成架构评审修订）
> **目标平台**：Windows 10 (1903+) / Windows 11 `x86_64-pc-windows-msvc`（主发布目标）；兼容 `aarch64-pc-windows-msvc`（可选扩展）
> **编译器与引擎基准**：Rust Edition 2024，`rustc 1.100.0`（锁定于 `rust-toolchain.toml`）；`gpui-kit = "1.0.0"`（底层 `gpui = "=0.3.0"` + `gpui_platform_windows` + `gpui_renderer_d3d11` Direct3D 11 硬件渲染）
> **工程红线**：严格遵守全工作区 `unsafe_code = "deny"`、`unwrap_used = "deny"`、`allow_attributes_without_reason = "warn"` 以及全仓 Zero-Emoji 纯矢量规范（本文档及所有代码、注释、脚本严禁包含任何 Unicode Emoji 字符）。

---

## 目录

1. [现状穿透审计与 Windows 差距总表](#1-现状穿透审计与-windows-差距总表)
2. [Windows 平台确定性工程契约 (`WIN-BC-01` ~ `WIN-BC-08`)](#2-windows-平台确定性工程契约-win-bc-01--win-bc-08)
3. [分阶段实施计划与精确改造规格 (`Milestone W1` ~ `W4`)](#3-分阶段实施计划与精确改造规格-milestone-w1--w4)
   - [3.1 Milestone W1 (P0)：桌面窗口框架、无黑框启动与 EXE/任务栏双图标嵌入](#31-milestone-w1-p0桌面窗口框架无黑框启动与-exe任务栏双图标嵌入)
   - [3.2 Milestone W2 (P1)：Windows 系统代理探测、子进程静默、CSV BOM 与跨平台文案对齐](#32-milestone-w2-p1windows-系统代理探测子进程静默csv-bom-与跨平台文案对齐)
   - [3.3 Milestone W3 (P1)：本地打包脚本、安装器路线与 CI/Release 流水线升级](#33-milestone-w3-p1本地打包脚本安装器路线与-cirelease-流水线升级)
   - [3.4 Milestone W4 (P1/P2)：四层验证体系与 Windows 真机验收清单](#34-milestone-w4-p1p2四层验证体系与-windows-真机验收清单)
4. [文件改动清单一览](#4-文件改动清单一览)
5. [可直接复用的解耦执行提示词 (`Windows Session Prompts`)](#5-可直接复用的解耦执行提示词-windows-session-prompts)

---

## 1. 现状穿透审计与 Windows 差距总表

### 1.1 已就绪的跨平台底座

经逐模块核查，Outspike 当前架构已经具备良好的 Windows 底层基础，核心数据流与存储层无需重写：

| 架构模块 | 当前实现与关键路径 | Windows 兼容结论 |
| :--- | :--- | :--- |
| **GPU 渲染内核** | `Cargo.toml` (`gpui-kit = "1.0.0"`) -> `Cargo.lock` (`gpui_platform_windows 0.3.0` + `gpui_renderer_d3d11 0.3.0`) | 自动使用 Direct3D 11 + DirectWrite + DirectComposition，无需额外配置图形库 |
| **Windows DPI 清单** | `gpui_platform 0.3.0` 在 `target_os = "windows"` 自动启用 `gpui/windows-manifest` | 已自动内嵌 `PerMonitorV2`、`SegmentHeap`、`Common-Controls v6` 清单（见 `WIN-BC-01` 防冲突契约） |
| **窗口退出生命周期** | `gpui 0.3.0` 默认 `QuitMode::Default => cfg!(not(target_os = "macos"))` | Windows/Linux 关闭最后一个主窗口时 GPUI 已自动调用 `cx.quit()`，无需额外手写关窗退出钩子 |
| **SQLite 与原子落盘** | `rusqlite 0.37` (`bundled`) + `atomic-write-file 0.3` | 零外部 SQLite DLL 依赖；WAL 并发读写正常 |
| **密钥安全存储** | `keyring 3` (`windows-native`)，见 `crates/outspike-storage/src/secrets.rs` | 生产态自动写入 Windows 凭据管理器（目标名 `youtube_api_key.com.outspike.app`）；测试/隔离目录自动回退本地文件 |
| **标准路径映射** | `directories 6` (`ProjectDirs` + `UserDirs`)，见 `crates/outspike-storage/src/paths.rs` | 自动映射至 `%APPDATA%\outspike\outspike\config`、`%LOCALAPPDATA%\outspike\outspike\cache` 与 `%USERPROFILE%\Downloads` |
| **TLS 与 HTTP 代理** | `ureq 3` (`rustls` + `platform-verifier` + `socks-proxy`) | `x86_64-pc-windows-msvc` 通过 `rustls` 默认 `prebuilt-nasm` 编译无需 CMake/NASM；原生接入 Windows 根证书存储 |
| **快捷键与输入粘贴** | `src/actions.rs` (`platform_shortcut!`) + `gpui-base 1.0.0` (`ctrl-v` / `ctrl-c` / `ctrl-x` / `ctrl-a`) | 全局快捷键已映射为 `Ctrl+K/N/R/E/B/I/L/W/Q/,`，输入框支持原生 `Ctrl+V` 粘贴 API Key |
| **基础 CI / Release** | `.github/workflows/ci.yml` 与 `.github/workflows/release.yml` | 已具备 `windows-latest` 的 clippy、无头单测和 ZIP 构建框架 |

### 1.2 源码审计发现的 Windows 差距矩阵（必须闭环项）

| 编号 | 优先级 | 问题分类 | 现状源码位置 | 根因与用户实际表现 | 目标修复方案 |
| :--- | :---: | :--- | :--- | :--- | :--- |
| **W-01** | **P0** | 缺失窗口控制三键、`HTCAPTION` 劫持、空窗口标题与高分屏高度约束 | `src/lib.rs:219-237`<br>`src/views/workspace.rs:173-481` | Windows 隐藏系统标题栏后未渲染 `Min/Max/Close`；非 macOS `zoom_window()` 与 `HTCAPTION` 双击冲突；`TitleBar` 的 `Drag` 区域若未对子交互控件调用 `.occlude()`，Windows `WM_NCLBUTTONDOWN(HTCAPTION)` 会因 `prevent_default()` 不改 `propagate` 而劫持点击/搜索框选字；`title: None` 导致任务栏与 Alt+Tab 标题空白；最小高度 `720px` 在 1080p@150% 笔记本（可用高 `672px`）会压入任务栏 | 迁移顶栏至 `gpui_kit::component::TitleBar`，所有交互控件/搜索框容器加 `.occlude()` + `prevent_default()`；设 `title: Some("Outspike".into())`；最小高度放宽至 `640px` |
| **W-02** | **P0** | 启动弹出黑色控制台窗 | `src/main.rs:1-3` | 缺少 `windows_subsystem = "windows"` 属性，双击 `outspike.exe` 会在 GUI 窗口背后残留黑底终端窗 | Release 构建启用 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`，补齐无控制台依赖的冒烟标记文件机制 |
| **W-03** | **P0** | EXE 与任务栏图标缺失 | `assets/`、`Cargo.toml`、`scripts/generate-icons.py` | 缺少 `assets/icon.ico` 与 `build.rs`；且 `gpui_platform_windows` 通过 `PCWSTR(1)` 加载任务栏图标 | 扩展 `generate-icons.py` 生成 6 档分辨率 `assets/icon.ico`（支持任意比例重采样含 `48x48`）；新增 `build.rs` 通过 `winresource` 以 ID `"1"` 嵌入图标与版本元数据（严禁重复嵌 manifest） |
| **W-04** | **P0** | `1120px` 最小宽度顶栏挤压与搜索框弹性失真 | `src/views/workspace.rs:321-352` | 中央搜索框写死 `.w(px(396.0))`；Windows 右侧新增 `102px`（`3 x 34px`）窗口三键后，在 `1120px`（尤其 `ZhCn` 下右侧宽约 `495px`）会横向挤压甚至把三键推出视口 | `outspike-titlebar` 与中央容器加 `.min_w_0()`；左右 spacer 用 `.flex_1().min_w_0()`，搜索框用 `.w(px(396.0)).flex_shrink().min_w(px(180.0))`，确保 `1440px` 满 `396px`、`1120px` 中英文均零溢出 |
| **W-05** | **P0/P1** | 系统代理自动探测缺失 + 设置页无法保存空代理 | `crates/outspike-core/src/youtube_api.rs:116-173`<br>`src/dialogs/settings_dialog.rs:518-523` | ① 第 3 级系统代理回退仅实现 macOS `scutil --proxy`；② `settings_dialog.rs:519-520` 在保存时将空代理强制回写为 `DEFAULT_LOCAL_PROXY`（`:7897`），导致用户清空代理后根本无法持久化启用系统代理自动探测 | ① 新增 Windows `reg query` 注册表探测（`from_utf8_lossy` 防中文系统 GBK 崩溃、兼容多格式 `ProxyEnable` / `ProxyServer`）与 60s 缓存；② 修复 `settings_dialog.rs` 允许保存 `""` 作为“自动系统代理”模式 |
| **W-06** | **P1** | 子进程调起闪黑框 + `yt-dlp` 直连模式穿透 | `crates/outspike-core/src/transcript.rs:559-625` | GUI 子系统下调用 `Command::new("yt-dlp")` 未设 `CREATE_NO_WINDOW` 会闪黑框；且代理设为 `"none"` 时省略 `--proxy` 导致 `yt-dlp` 仍读取系统代理 | 统一注入 `CommandExt::creation_flags(0x0800_0000)` 静默启动 `yt-dlp` 与 `reg`；当 `proxy_setting` 为 `"none"` 时向 `yt-dlp` 显式传 `--proxy ""` 强制直连 |
| **W-07** | **P1** | UI 文案写死 `Cmd+` 与 `Keychain/钥匙串`，且集成测试写死 `(Cmd+K)` | `src/views/workspace.rs`、`src/views/inspector.rs`、`src/views/radar_grid.rs`、`src/states/app_store.rs`、`src/dialogs/settings_dialog.rs`、`crates/outspike-core/src/i18n.rs`、`tests/headless_ui_suite.rs` | 15+ 处面向用户文案硬编码 `Cmd+` 与 `macOS Keychain` / `OS Keychain` / `系统钥匙串`；`headless_ui_suite.rs:127-190` 写死断言 `(Cmd+K)`，改完文案后会直接导致 Windows/Linux CI 失败 | 抽离 `PRIMARY_MOD` 与跨平台密钥库文案（覆盖已保存/未保存双分支及 `radar_grid.rs:866`），同步更新 `headless_ui_suite.rs` 平台断言 |
| **W-08** | **P1** | 缺少本地 Windows 打包脚本、Inno Setup CI 安装步骤与冒烟门禁 | `scripts/`、`.github/workflows/ci.yml`、`.github/workflows/release.yml` | 仅有 `scripts/package-macos.sh`；`windows-latest`（Windows Server 2025）已不再预装 Inno Setup，且默认不含 `ChineseSimplified.isl`；`ci.yml` 在 Windows Git Bash 用 `$(mktemp -d)` 存在 POSIX 路径隐患 | 新增 `scripts/package-windows.ps1`（正确超时控制、环境恢复、`$LASTEXITCODE` 检查、`-Force`）；新增 `scripts/windows/outspike.iss`；升级 `ci.yml` 与 `release.yml`（显式安装 Inno Setup、`upload-artifact` 与 `.sha256`） |
| **W-09** | **P1** | Windows Excel 打开导出 CSV 中文乱码 | `crates/outspike-storage/src/exporter.rs:41-48` | 当前导出 `.csv` 为无 BOM UTF-8，Windows 下双击用 Excel 打开会按系统 ANSI（CP936/GBK）解码导致中文标题乱码 | 在 `write_outlier_export_file` 写入 `ExportFormat::Csv` 时前置 UTF-8 BOM（`\u{FEFF}`）并补充存储单测 |
| **W-10** | **P2** | 日志目录无 Windows 可达入口与双语文档补齐 | `src/lib.rs:161-175`、`src/dialogs/settings_dialog.rs`、`README.md`、`README.zh-CN.md` | `OpenLogsFolder` 仅挂在应用菜单栏（Windows 透明顶栏无原生 Win32 菜单栏，用户无法触发），且仅弹 Toast 未打开文件夹；文档缺 Windows 构建、ARM64 `clang-cl` 与路径说明 | 使用 GPUI 原生 `cx.open_with_system(&logs_dir)`（非隔离态），并在 `SettingsDialog` 本地缓存卡片补「打开日志目录」按钮；补齐双语 README |

---

## 2. Windows 平台确定性工程契约 (`WIN-BC-01` ~ `WIN-BC-08`)

在编写任何 Windows 适配代码前，必须严格遵守以下经底层 crate 源码穿透核实过的 8 条硬性契约：

### `WIN-BC-01`：禁止在 `build.rs` 中重复嵌入 Windows Manifest（防 `CVT1100` 链接崩溃）
- **源码证据**：`gpui_platform 0.3.0`（`Cargo.toml:149-153`）在 `target_os = "windows"` 强制开启了 `gpui/windows-manifest`，`gpui-0.3.0/build.rs` 已通过 `embed-resource` 编入 `1 RT_MANIFEST "gpui.manifest.xml"`（含 `PerMonitorV2` DPI 感知、`SegmentHeap` 内存分配器与 `Common-Controls 6.0`）。
- **强制约束**：Outspike 根目录 `build.rs` 调用 `winresource::WindowsResource` 时，**严禁**调用 `.set_manifest(...)` 或 `.set_manifest_file(...)`，否则 MSVC 链接器会直接报错 `CVTRES : fatal error CVT1100: duplicate resource. type:MANIFEST, name:1`。
- **验证要求**：因根 `Cargo.toml` 同时包含 `[lib]`、`[[bin]]` 与集成测试，须在 Windows CI 验证 `cargo test --workspace` 与 `cargo build --release` 均无 `CVT1100` 冲突。

### `WIN-BC-02`：应用图标必须以整型资源 ID `"1"` 嵌入（同时点亮 EXE 与任务栏图标）
- **源码证据**：`gpui_platform_windows-0.3.0/src/platform.rs:1741-1756` 的 `load_icon()` 写死了：
  ```rust
  LoadImageW(Some(module.into()), windows::core::PCWSTR(1 as _), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED)
  ```
- **强制约束**：`build.rs` 必须显式调用 `res.set_icon_with_id("assets/icon.ico", "1")`，避免依赖库默认 ID 变更导致任务栏与 Alt+Tab 图标空白。
- **`.ico` 规范**：`assets/icon.ico` 必须包含 `16x16`、`32x32`、`48x48`、`64x64`、`128x128`、`256x256` 共 6 档 32-bit RGBA PNG 帧，适配 `100%` 至 `250%` DPI 缩放下的任务栏、桌面与高分屏展示。

### `WIN-BC-03`：标题栏复用 `TitleBar` + 交互控件 `.occlude()` 防 `HTCAPTION` 劫持 + 非空窗口标题
- **源码证据**：
  1. `gpui-component-1.0.0/src/title_bar.rs:444-622` 提供 Windows 原生 `WindowControlArea::Min/Max/Close` 按钮（图标全部内置于 `gpui-kit-assets` 默认包 `default-icons.txt:104-107`）、Win11 Snap Layouts 悬停分屏、平台化双击处理与 `GlobalState::suppress_text_selection(cx)`。
  2. **关键 Win32 事件机制**：`TitleBar` 的内层 `"bar"` 容器带有 `.window_control_area(WindowControlArea::Drag)`（`title_bar.rs:589`）。在 `gpui-0.3.0/src/window.rs:2598-2604` 中，`on_hit_test_window_control` 会检查 `window.mouse_hit_test.ids` 是否包含 drag hitbox；而在 `gpui_platform_windows-0.3.0/src/events.rs:1093-1113` 中，`WM_NCLBUTTONDOWN(HTCAPTION)` 通过 `let handled = !func(input).propagate;` 判定是否消费——**`window.prevent_default()` 不会把 `propagate` 置为 `false`**（`window.rs:6773-6776`）。若顶栏内的按钮与 `topbar-quick-search` 未调用 `.occlude()`，Windows 会将点击/选字拖拽/右键全部交给 `DefWindowProcW(HTCAPTION)` 处理，导致按钮点击被吞、搜索框双击触发窗口最大化！
  3. **窗口标题**：`gpui_platform_windows-0.3.0/src/window.rs:492-499` 用 `titlebar.title.unwrap_or("")` 作为 Win32 `CreateWindowExW` 窗口名；而 macOS 在 `appears_transparent: true` 下会自动隐藏原生标题文字（`gpui_platform_macos-0.3.0/src/window.rs:1266-1270`）。因此应将 `TitlebarOptions.title` 设为 `Some("Outspike".into())`，既不破坏 macOS 沉浸顶栏，又保证 Windows 任务栏预览与 Alt+Tab 正确显示 `"Outspike"`。
  4. **退出生命周期**：`gpui-0.3.0/src/app.rs:3584-3592` 默认已启用 `QuitMode::Default => cfg!(not(target_os = "macos"))`，关闭最后窗口时自动 `cx.quit()`，无需重复注册 `cx.on_window_closed`。
- **强制约束**：
  - `WorkspaceView::render_titlebar` 改为以 `gpui_kit::component::TitleBar::new()` 为外层宿主，移除手写 `titlebar_should_move` 与手动拖拽/非 macOS `zoom_window()` 逻辑。
  - 顶栏中**所有交互区域**（左侧 `btn-toggle-sidebar` 包裹层、中央 `topbar-quick-search` 容器、右侧胶囊与按钮组）必须调用 `.occlude()` 阻断背后的 `Drag` hitbox，并保留 `on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())` 兼容 macOS/Linux；仅品牌标识与空白留白保持非遮挡，保留原生拖拽与双击最大化。
  - 保留全部现有 `headless_ui_suite.rs` 依赖的控件 ID（`btn-toggle-sidebar`、`topbar-quick-search`、`btn-toggle-locale`、`btn-toggle-theme`、`btn-open-settings`、`btn-toggle-inspector`）以及 `TOPBAR_CONTROL_HEIGHT` (`30px`) 精确高度。

### `WIN-BC-04`：GUI 子系统无黑框 + 确定性无控制台冒烟校验契约
- **强制约束**：
  1. `src/main.rs` 顶部添加：
     ```rust
     #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
     ```
     保证 Release 构建双击 `outspike.exe` 零控制台黑框，同时 `cargo run`（Debug 模式）保留终端日志输出便于排障。
  2. 扩展 `src/lib.rs` 的 `OUTSPIKE_SMOKE_TEST=1` 钩子：除保留 `println!("OUTSPIKE_SMOKE_OK");` 外，同时记录 `tracing::info!("OUTSPIKE_SMOKE_OK");`，并在设置了环境变量 `OUTSPIKE_SMOKE_MARKER_FILE=<path>` 时先确保父目录存在再写入 `"OUTSPIKE_SMOKE_OK\n"` 后退出。这样在 Windows Release（GUI 子系统默认脱离控制台 stdout）下，打包脚本可通过检查 marker 文件与进程退出码 `0` 实现 100% 确定性首帧校验。

### `WIN-BC-05`：Windows 子进程零黑框执行与零 `unsafe` 规范
- **强制约束**：在 `outspike-core` 中任何使用 `std::process::Command` 的位置（`yt-dlp` 字幕兜底、`reg query` 代理探测），必须经过统一的 `configure_hidden_command(&mut Command)` 辅助函数：
  ```rust
  pub(crate) fn configure_hidden_command(cmd: &mut std::process::Command) {
      #[cfg(target_os = "windows")]
      {
          use std::os::windows::process::CommandExt as _;
          const CREATE_NO_WINDOW: u32 = 0x0800_0000;
          cmd.creation_flags(CREATE_NO_WINDOW);
      }
      #[cfg(not(target_os = "windows"))]
      {
          let _ = cmd;
      }
  }
  ```
- 该实现完全基于 Rust 标准库安全封装，100% 满足工作区 `unsafe_code = "deny"`。

### `WIN-BC-06`：Windows 系统代理三级解析与 UI 可配置契约
- **三级优先级**（`crates/outspike-core/src/youtube_api.rs`）：
  1. 显式配置项（`"none"` 强制直连；非空 URI 直接使用）
  2. 标准环境变量（`HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY`）
  3. 操作系统系统代理自动回退（60 秒 TTL 缓存）：
     - macOS：`scutil --proxy`
     - Windows：读取 `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings` 下的 `ProxyEnable`（非零即启用，兼容 `0x1` / `0x00000001` / `1`）与 `ProxyServer`
- **编码与边界安全**：
  - 中文 Windows 下 `reg query` 输出采用系统 OEM/CP936（GBK）编码，必须使用 `String::from_utf8_lossy(&out.stdout)` 解析（不可使用遇到单个非 ASCII 字节就返回 `None` 的 `String::from_utf8`），并可仅精准查询目标键值。
  - **不支持执行 PAC 脚本（`AutoConfigURL`）**：若用户代理软件运行在纯 PAC 模式，需改用系统全局代理、TUN 模式或在 Outspike 设置中填入显式代理地址（须在设置说明与文档中注明）。
- **`ProxyServer` 多格式解析规则**（纯函数 `parse_wininet_proxy_server(&str) -> Option<String>`，全平台可单测）：
  - 统一代理格式：`127.0.0.1:7897` -> `http://127.0.0.1:7897`；已含协议头（`http://...`、`https://...`、`socks5://...`、`socks5h://...`）原样保留。
  - 分协议格式：`http=127.0.0.1:7897;https=127.0.0.1:7897;socks=127.0.0.1:7898` -> 优先级 `https=` > `http=` > `socks=`；若值本身已带 `://`（如 `https=http://127.0.0.1:7897` 或 `socks=socks5://127.0.0.1:7898`），不得重复拼接协议头；裸 `socks=` 规范化为 `socks5://...`。
  - 空值、空白、`ProxyEnable == 0` -> 返回 `None`（回退直连）。
- **Settings 持久化闭环**：`src/dialogs/settings_dialog.rs` 保存设置时，**不得**将空字符串回写为 `DEFAULT_LOCAL_PROXY`，必须允许保存 `""` 以真实启用「系统代理自动探测」（顶栏胶囊随之显示 `Sys Proxy` / `系统代理`）。

### `WIN-BC-07`：静态 CRT 独立分发契约
- **强制约束**：Release 打包编译统一携带 `RUSTFLAGS="-C target-feature=+crt-static"`，将 MSVC C 运行时静态链接进 `outspike.exe`，确保干净的 Windows 10/11 系统无需预装 Visual C++ Redistributable 即可直接双击运行。
- **验证点**：构建后通过 `dumpbin /dependents outspike.exe`（或 PowerShell PE 导入表检查）确认不依赖 `VCRUNTIME140.dll` / `MSVCP140.dll`，仅依赖 Windows 系统内置 DLL（`KERNEL32.dll`、`USER32.dll`、`D3D11.dll`、`DXGI.dll`、`DWRITE.dll`、`ADVAPI32.dll`、`WS2_32.dll` 等）。

### `WIN-BC-08`：平台感知快捷键、系统术语与 Excel CSV 兼容性统一
- **强制约束**：
  - 在 `outspike_core::i18n` 中提供集中式修饰键常量与平台化占位符：
    ```rust
    pub const PRIMARY_MOD: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    ```
  - 消除全仓面向用户 UI 中的硬编码 `"Cmd+"` 与 `"Keychain"` / `"钥匙串"`（含 `settings_dialog.rs` 已存储与未存储双分支、`radar_grid.rs:866`、`inspector.rs`、`workspace.rs`、`app_store.rs`），并同步更新 `tests/headless_ui_suite.rs` 中的占位符断言。
  - `SettingsDialog` 的凭据存储状态文案按平台区分（已存储 / 未存储两态）：
    - macOS：`macOS Keychain Encrypted` / `macOS 钥匙串已加密存储`；未存：`Stored in macOS Keychain` / `将加密存入 macOS 钥匙串`
    - Windows：`Windows Credential Manager Encrypted` / `Windows 凭据管理器已加密存储`；未存：`Stored in Windows Credential Manager` / `将加密存入 Windows 凭据管理器`
    - Linux：`OS Secret Service Encrypted` / `系统密钥环已加密存储`；未存：`Stored in OS Secret Service` / `将加密存入系统密钥环`
  - CSV 落盘导出（`crates/outspike-storage/src/exporter.rs`）统一写入 UTF-8 BOM（`\u{FEFF}`），确保 Windows Excel 双击直开中文与特殊字符零乱码。

---

## 3. 分阶段实施计划与精确改造规格 (`Milestone W1` ~ `W4`)

### 3.1 Milestone W1 (P0)：桌面窗口框架、无黑框启动与 EXE/任务栏双图标嵌入

**目标**：让 Outspike 在 Windows 上达到“原生应用第一印象”——双击无黑框、文件与任务栏均显示高分雷达图标、任务栏与 Alt+Tab 正确显示 `"Outspike"` 标题、窗口右上角具备完整原生 Min/Max/Restore/Close 按钮且支持 Windows 11 分屏、顶栏所有按钮和搜索框交互零劫持、`1120px` 最小宽度零挤压。

#### W1-1：生成多分辨率 `assets/icon.ico`
- **改动文件**：`scripts/generate-icons.py`、新增产出的 `assets/icon.ico`（以及视仓库策略决定是否同时提交 `docs/outspike-icon-a-1024.png` 或默认以已追踪的 `assets/icon.png` 为源）
- **实现要求**：
  1. 在 `scripts/generate-icons.py` 中新增零第三方依赖的纯 Python PNG-in-ICO 编码函数 `write_ico_from_pngs(dest_ico: Path, frames: list[tuple[int, bytes]])`：
     - 写入 6 字节 `ICONDIR`（`reserved=0, type=1, count=len(frames)`）
     - 为每帧写入 16 字节 `ICONDIRENTRY`（`width = 0 if dim == 256 else dim`，`height = 0 if dim == 256 else dim`，`color_count=0`，`reserved=0`，`planes=1`，`bit_count=32`，`bytes_in_res=len(png_bytes)`，`image_offset`）
     - 顺序写入 `16, 32, 48, 64, 128, 256` 六档 PNG 字节流
  2. 缩放策略（注意 `48x48` 非 2 的幂次，不能仅靠 2x2 降采样）：
     - macOS 下优先使用系统内置 `sips -z <dim> <dim>`（支持任意外部 PNG 输入与高质量任意尺寸重采样）；
     - 非 macOS 下若检测到 `Pillow` (`PIL.Image`) 则使用 `Image.Resampling.LANCZOS` 缩放任意源图；若无 `Pillow` 且未指定外部 PNG，则基于内置 SDF 渲染器或通用区域盒式（area-box）重采样直接输出各档 RGBA PNG（若在无 `sips` 且无 `Pillow` 的环境传入外部 PNG，明确报错提示安装 Pillow 而不是静默产出坏图标）。
  3. 立即基于主源图（优先 `docs/outspike-icon-a-1024.png` 若存在，否则 `assets/icon.png`）生成并提交 `assets/icon.ico`（若保留 `docs/outspike-icon-a-1024.png` 作为主源图，请一并 `git add` 追踪，避免文档命令不可复现）。

#### W1-2：新增 Windows 资源构建脚本 `build.rs`
- **改动文件**：根 `Cargo.toml`、新增根目录 `build.rs`
- **Cargo.toml 新增段落**：
  ```toml
  [target.'cfg(windows)'.build-dependencies]
  winresource = "0.1"
  ```
- **`build.rs` 精确契约**（严格遵守 `WIN-BC-01`、`WIN-BC-02` 与 workspace clippy lints）：
  ```rust
  fn main() {
      println!("cargo:rerun-if-changed=build.rs");
      println!("cargo:rerun-if-changed=assets/icon.ico");

      #[cfg(windows)]
      embed_windows_resources();
  }

  #[cfg(windows)]
  fn embed_windows_resources() {
      let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
      if target_os != "windows" {
          return;
      }
      let mut res = winresource::WindowsResource::new();
      // WIN-BC-02: gpui_platform_windows::load_icon() loads integer resource ID 1 (PCWSTR(1)).
      // WIN-BC-01: Do NOT call set_manifest(); gpui 0.3.0 already embeds 1 RT_MANIFEST.
      res.set_icon_with_id("assets/icon.ico", "1");
      res.set("ProductName", "Outspike");
      res.set(
          "FileDescription",
          "Native GPU-accelerated YouTube outlier scout and teardown studio",
      );
      res.set("LegalCopyright", "Copyright (c) 2026 Outspike Contributors");
      if let Err(err) = res.compile() {
          panic!("failed to compile Windows icon/version resources: {err}");
      }
  }
  ```

#### W1-3：Release 隐藏控制台 + 确定性冒烟标记
- **改动文件**：`src/main.rs`、`src/lib.rs`
- **`src/main.rs`**：
  ```rust
  #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

  fn main() {
      outspike::run();
  }
  ```
- **`src/lib.rs` 冒烟逻辑升级**（约 `L250-L256`）：
  ```rust
  if std::env::var("OUTSPIKE_SMOKE_TEST").is_ok_and(|v| v == "1") {
      window.on_next_frame(|_window, cx| {
          tracing::info!("OUTSPIKE_SMOKE_OK");
          println!("OUTSPIKE_SMOKE_OK");
          if let Ok(marker) = std::env::var("OUTSPIKE_SMOKE_MARKER_FILE")
              && !marker.trim().is_empty()
          {
              let marker_path = std::path::Path::new(&marker);
              if let Some(parent) = marker_path.parent()
                  && !parent.as_os_str().is_empty()
              {
                  let _ = std::fs::create_dir_all(parent);
              }
              let _ = std::fs::write(marker_path, "OUTSPIKE_SMOKE_OK\n");
          }
          cx.quit();
      });
  }
  ```

#### W1-4：迁移顶栏至 `gpui_kit::component::TitleBar`、阻断 `HTCAPTION` 劫持并修复 `1120px` 弹性宽度
- **改动文件**：`src/views/workspace.rs`、`src/lib.rs`、`crates/outspike-storage/src/settings.rs`、`tests/headless_ui_suite.rs`
- **实现要求**：
  1. 在 `src/views/workspace.rs` 中引入 `gpui_kit::component::TitleBar`，移除 `WorkspaceView` 中多余的 `titlebar_should_move: bool` 字段与手动 `on_mouse_down` / `on_mouse_move` / `on_mouse_up` / `zoom_window` 逻辑，改由 `TitleBar::new()` 统一托管。
  2. **精确顶栏结构（修复 Flexbox 宽度压缩 + `.occlude()` 防 `HTCAPTION` 劫持）**：
     ```rust
     let left_pad = if cfg!(target_os = "macos") && !window.is_fullscreen() {
         px(78.0)
     } else {
         px(14.0)
     };
     let right_content_pad = if cfg!(target_os = "macos") {
         px(14.0)
     } else {
         px(8.0)
     };

     TitleBar::new()
         .h(TITLEBAR_HEIGHT)
         .pl(left_pad)
         .pr(px(0.0))
         .bg(pal.bg_sidebar)
         .border_color(pal.border)
         .child(
             h_flex()
                 .id("outspike-titlebar")
                 .size_full()
                 .min_w_0()
                 .items_center()
                 .justify_between()
                 .gap_3()
                 .pr(right_content_pad)
                 .child(
                     // Left: Brand + OUTSPIKE + GPUI 120Hz (非遮挡，支持拖拽) + Sidebar Toggle (.occlude())
                     h_flex()
                         .flex_shrink_0()
                         .items_center()
                         .gap_2()
                         .child(/* Brand icon + OUTSPIKE + GPUI 120Hz */)
                         .child(
                             div()
                                 .occlude()
                                 .child(/* btn-toggle-sidebar，保留 prevent_default() */),
                         ),
                 )
                 .child(
                     // Center: 左右 spacer 仅吸收富余空间 (flex_1 + min_w_0)；
                     // 搜索框容器使用 w(396) + flex_shrink + min_w(180) + occlude()：
                     // 1440px 下满宽 396px，1120px 下 spacer 先归零再平滑收缩搜索框，且绝不触发 HTCAPTION 劫持。
                     h_flex()
                         .flex_1()
                         .min_w_0()
                         .h_full()
                         .items_center()
                         .justify_center()
                         .child(div().flex_1().min_w_0().h_full())
                         .child(
                             div()
                                 .w(px(396.0))
                                 .flex_shrink()
                                 .min_w(px(180.0))
                                 .h(TOPBAR_CONTROL_HEIGHT)
                                 .occlude()
                                 .on_mouse_down(MouseButton::Left, |_, window, _| {
                                     window.prevent_default();
                                 })
                                 .child(fixed_height_input(
                                     Input::new(&self.quick_search)
                                         .id("topbar-quick-search")
                                         .cleanable(true)
                                         .prefix(Icon::new(IconName::Search).size(px(14.0)))
                                         .suffix(Kbd::label(shortcut_hint).outline()),
                                     TOPBAR_CONTROL_HEIGHT,
                                 )),
                         )
                         .child(div().flex_1().min_w_0().h_full()),
                 )
                 .child(
                     // Right: Quota + Proxy + Locale + Theme + Settings + Inspector (.occlude() 阻断 HTCAPTION)
                     h_flex()
                         .flex_shrink_0()
                         .items_center()
                         .gap_2()
                         .occlude()
                         .child(/* 既有右侧 6 枚控件，均保留 TOPBAR_CONTROL_HEIGHT 与 prevent_default() */),
                 ),
         )
     ```
  3. **窗体选项与高分屏高度适配（`src/lib.rs:219-241` & `crates/outspike-storage/src/settings.rs:58-60`）**：
     - 将 `TitlebarOptions.title` 由 `None` 改为 `Some("Outspike".into())`（macOS 下 `appears_transparent: true` 自动隐藏系统标题文字，Windows 下任务栏悬停预览与 Alt+Tab 正常显示 `"Outspike"`）。
     - 保留 `appears_transparent: true`、`traffic_light_position: Some(point(px(14.0), px(14.0)))`、`app_owns_titlebar_drag: true` 与 `show: cfg!(not(target_os = "macos"))`。
     - 将 `window_min_size` 高度由 `720.0` 放宽至 `640.0`（即 `1120 x 640`，同步更新 `WindowGeometry::sanitized`），并将初始窗口高度计算调整为 `win_size.height = win_size.height.min(ds.height * 0.88).max(px(640.0))`，防止 Windows 常见 `1920x1080 @ 150%` 缩放笔记本（逻辑分辨率 `1280x720`，扣除任务栏可用高 `672px`）上底部状态栏被任务栏遮挡。
     - **关于关窗退出**：已源码核实 `gpui 0.3.0` 的 `QuitMode::Default` 在非 macOS 平台自动在最后窗口关闭时 `cx.quit()`，无需新增 `cx.on_window_closed` 钩子（若未来需覆写关闭前逻辑，注意其签名为 `cx.on_window_closed(|cx, _window_id| { ... })`）。
  4. **无头测试回归（`tests/headless_ui_suite.rs`）**：
     - 新增测试覆盖 `1120x640`（或 `1120x720`）与 `1440x900` 两种窗口尺寸，并同时测试 **`Locale::En` 与 `Locale::ZhCn`** 两种语言：
       - 断言所有顶栏控件 `height == TOPBAR_CONTROL_HEIGHT` (`30px`)；
       - 断言 `1440x900` 下 `topbar-quick-search` 宽度保持完整 `396px`；
       - 断言 `1120px` 下 `topbar-quick-search` 宽度 `>= 180px`、无重叠，且最右侧控件 `btn-toggle-inspector` 不越过窗口右边界（Windows 下不与 `window-controls` 重叠）。

---

### 3.2 Milestone W2 (P1)：Windows 系统代理探测、子进程静默、CSV BOM 与跨平台文案对齐

**目标**：消除所有 macOS 专属假设，打通 Windows 系统代理保存与自动探测闭环、子进程静默、Excel UTF-8 CSV 导出、日志目录一键打开与全仓跨平台文案。

#### W2-1：Windows 系统代理自动探测（WinINET 注册表）与设置页空代理保存修复
- **改动文件**：`crates/outspike-core/src/youtube_api.rs`、`crates/outspike-core/tests/core_suite.rs`、`src/dialogs/settings_dialog.rs`
- **实现规格**：
  1. 抽取公共纯函数（全平台编译、可在 macOS/Linux/Windows 上跑单测）：
     - `pub fn parse_wininet_proxy_server(raw: &str) -> Option<String>`
       - 处理单值：`"127.0.0.1:7897"` -> `Some("http://127.0.0.1:7897")`；已含 `://`（`"http://..."`、`"https://..."`、`"socks5://..."`、`"socks5h://..."`）直接原样返回。
       - 处理分号分隔键值：`"http=127.0.0.1:7897;https=127.0.0.1:7898;socks=127.0.0.1:7899"` -> 优先级 `https=` > `http=` > `socks=`；若值内本身已含 `://`（如 `https=http://127.0.0.1:7897` 或 `socks=socks5://127.0.0.1:7898`）直接保留，否则 `https=`/`http=` 前置 `http://`、`socks=` 前置 `socks5://`。
     - `pub fn parse_windows_reg_proxy_output(output: &str) -> Option<String>`
       - 解析 `reg query "HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings"` 输出：
       - `ProxyEnable` 兼容任意非零整型/十六进制表示（如 `0x1`、`0x00000001`、`1`，忽略大小写）；为 `0` / `0x0` 或缺失则返回 `None`。
       - 提取 `ProxyServer` 行的 `REG_SZ` 值（取 `REG_SZ` 之后并 `trim()`）并交给 `parse_wininet_proxy_server`。
  2. 平台探测函数 `detect_windows_system_proxy() -> Option<String>`：
     - 复用 60 秒 TTL 缓存（与 macOS `SCUTIL_PROXY_CACHE` 合并为通用 `SYSTEM_PROXY_CACHE`）。
     - 在 `#[cfg(target_os = "windows")]` 下通过 `Command::new("reg")` + `configure_hidden_command(&mut cmd)`（`CREATE_NO_WINDOW`）执行查询，并使用 **`String::from_utf8_lossy(&out.stdout)`** 解码（防止中文 Windows 下注册表键中其他项含 GBK 字节导致 `from_utf8` 整体失败）。
  3. 在 `resolve_proxy_setting` 中统一调用 `detect_system_proxy()`：
     - macOS 返回 `macos-scutil ({uri})`
     - Windows 返回 `windows-inet ({uri})`
  4. **修复 `SettingsDialog` 无法保存空代理的缺陷（`src/dialogs/settings_dialog.rs:518-523`）**：
     - 将保存逻辑由：
       ```rust
       let clean_proxy: SharedString = if raw_proxy.is_empty() {
           DEFAULT_LOCAL_PROXY.into()
       } else {
           raw_proxy.clone().into()
       };
       ```
       改为直接保留 `let clean_proxy: SharedString = raw_proxy.into();`（允许空字符串 `""` 持久化写入 `settings.json`，顶栏胶囊随之展示 `Sys Proxy` / `系统代理` 并走系统代理自动探测）。
     - 更新输入框占位符与下方提示文案：明确说明“留空 = 自动跟随系统代理（支持环境变量与 macOS/Windows 系统手动代理，不含 PAC 脚本）；填 `none` = 强制直连”。
  5. 在 `crates/outspike-core/tests/core_suite.rs` 中补充至少 7 组单元测试：覆盖 `ProxyEnable=0x0`、`ProxyEnable=0x00000001`、纯 `host:port`、`https=` 优先、`https=http://...` 防重复协议头、`socks=` 回退、以及包含非 UTF-8 替换字符/多余空格的场景。

#### W2-2：`yt-dlp` 子进程在 Windows 上静默执行与直连语义对齐
- **改动文件**：`crates/outspike-core/src/transcript.rs`
- **实现要求**：
  - `is_yt_dlp_available()` 与 `run_yt_dlp_in_dir()` 中构造的 `Command::new("yt-dlp")` 均调用 `configure_hidden_command(&mut cmd)`（`CREATE_NO_WINDOW = 0x0800_0000`）。
  - 代理参数对齐：当 `trimmed_proxy.eq_ignore_ascii_case("none")` 时，向 `yt-dlp` 显式传入 `cmd.args(["--proxy", ""])`（防止 `yt-dlp` 自动继承 Windows 系统代理）；非空则传 `--proxy <uri>`；为空则省略参数以允许 `yt-dlp` 自动继承环境变量/系统代理。
  - 验证在 Windows `PATH` 包含 `yt-dlp.exe` 时可正常拉取字幕且无终端闪屏；未安装时优雅回退至纯 Rust `timedtext` 或提示无字幕，不报错崩溃。

#### W2-3：全仓快捷键提示、密钥库术语平台化与集成测试同步
- **改动文件**：
  - `crates/outspike-core/src/i18n.rs`
  - `src/views/workspace.rs`
  - `src/views/inspector.rs`
  - `src/views/radar_grid.rs`
  - `src/states/app_store.rs`
  - `src/dialogs/settings_dialog.rs`
  - `tests/headless_ui_suite.rs`
- **精确替换清单**：
  1. `crates/outspike-core/src/i18n.rs`：
     - 新增 `pub const PRIMARY_MOD: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };`
     - `EN_STRINGS.search_placeholder` 与 `ZH_CN_STRINGS.search_placeholder` 按 `if cfg!(target_os = "macos")` 分别生成 `"(Cmd+K)"` / `"(Ctrl+K)"`。
  2. `src/views/workspace.rs`：
     - `btn-toggle-sidebar`（`+B`）、`btn-toggle-locale`（`+L`）、`btn-open-settings`（`+,`）、`btn-toggle-inspector`（`+I`）全部使用 `PRIMARY_MOD`。
  3. `src/views/inspector.rs`、`src/views/radar_grid.rs`、`src/states/app_store.rs`：
     - 所有引导文案与按钮中的 `Cmd+,`、`Cmd+K`、`Cmd+I` 全部改为动态使用 `PRIMARY_MOD`。
     - **补齐 `src/views/radar_grid.rs:866`**：将中文引导文案中的 `（加密存入系统钥匙串）` 同步改为按平台显示密钥库名称（macOS `macOS 钥匙串` / Windows `Windows 凭据管理器` / Linux `系统密钥环`）。
  4. `src/dialogs/settings_dialog.rs`：
     - 同时更新 `had_stored_key == true`（`L270`）与 `else`（`L272`）两个分支的密钥状态文案，消除残留的 `macOS Keychain` / `OS Keychain` / `系统钥匙串` 硬编码。
     - 保存按钮英文文案由 `"Save to Keychain"`（`L515`）改为跨平台 `"Save Settings"`（或 `"Save Credentials"`）。
  5. **同步更新 `tests/headless_ui_suite.rs`（`L127-L190`）**：
     - 将 3 处硬编码断言 `Some("Quick scout any keyword... (Cmd+K)")` / `Some("输入任意关键词突击扫描... (Cmd+K)")` 改为对比 `Locale::En.strings().search_placeholder` 与 `Locale::ZhCn.strings().search_placeholder`（并单独断言 `PRIMARY_MOD` 与目标平台匹配），防止 Windows/Linux CI 失败。

#### W2-4：使用 GPUI 原生 `open_with_system` 打开日志目录并补齐 Windows 可达入口
- **改动文件**：`src/lib.rs`（`OpenLogsFolder` action 处理器，约 `L161-L175`）、`src/dialogs/settings_dialog.rs`
- **实现要求**：
  - 在 `OpenLogsFolder` 处理器中，确保创建 `logs_dir` 后，若 `!paths.is_isolated`，直接调用 GPUI 0.3.0 原生跨平台接口 **`cx.open_with_system(&logs_dir)`**（Windows 底层走 `ShellExecuteW`、macOS 走 `NSWorkspace`、Linux 走 `xdg-open`，无需手动 `Command::new("explorer" / "open" / "xdg-open")`），并继续弹 Toast 显示路径。
  - **补齐 Windows 入口**：因为 Windows 透明标题栏下没有原生 Win32 顶部菜单栏，用户无法点击 `Help -> Open Logs Folder`；在 `SettingsDialog` 的「Local SQLite & Thumbnail Cache」卡片内（`Clear 24h Cache` 按钮旁）新增一个轻量按钮 `btn-open-logs-folder`（图标 `IconName::FolderOpen`，文案 `Logs` / `打开日志`），点击后同样执行创建目录 + `!paths.is_isolated` 时调用 `cx.open_with_system(&logs_dir)` + Toast 反馈。

#### W2-5：CSV 导出前置 UTF-8 BOM（保障 Windows Excel 中文零乱码）
- **改动文件**：`crates/outspike-storage/src/exporter.rs`、`crates/outspike-storage/tests/storage_suite.rs`
- **实现要求**：
  - 在 `write_outlier_export_file` 写入 `ExportFormat::Csv` 时，先写入 UTF-8 BOM 字节序列 `[0xEF, 0xBB, 0xBF]`（或 `"\u{FEFF}"`），再写入 `serialize_outliers_csv(outliers)` 正文（保持 `outspike-core::export::serialize_outliers_csv` 仍为纯 RFC 4180 文本，同时让磁盘 `.csv` 文件在 Windows Excel 双击打开时自动识别 UTF-8）。
  - 在 `storage_suite.rs` 补充断言：导出的 `.csv` 文件以 `b"\xEF\xBB\xBF"` 开头，且 JSON 文件不带 BOM。

---

### 3.3 Milestone W3 (P1)：本地打包脚本、安装器路线与 CI/Release 流水线升级

**目标**：建立与 macOS `scripts/package-macos.sh` 同等级别的 Windows 一键构建/冒烟/打包流水线，并提供绿色便携版 `.zip` 与标准安装器 `.exe`（Inno Setup）双形态路线。

#### W3-1：新增 `scripts/package-windows.ps1`
- **脚本职责与完整流水线**（严格兼容 PowerShell 7 与 Windows PowerShell 5.1）：
  ```powershell
  param(
      [string]$Target = "x86_64-pc-windows-msvc",
      [switch]$SkipSmoke,
      [switch]$BuildInstaller
  )
  $ErrorActionPreference = "Stop"
  ```
  关键工程约束（必须在脚本中逐条落地）：
  1. **外部命令退出码强校验**：封装 `Invoke-Checked { ... }` 或在每次调用 `rustup`、`cargo`、`ISCC.exe` 后显式检查 `if ($LASTEXITCODE -ne 0) { throw "..." }`（PowerShell `$ErrorActionPreference = "Stop"` 不会自动因外部 EXE 非 0 退出而中止）。
  2. **环境变量作用域隔离**：使用 `try { ... } finally { ... }` 备份并在结束时还原 `$env:RUSTFLAGS`、`$env:OUTSPIKE_SMOKE_TEST`、`$env:OUTSPIKE_CONFIG_DIR`、`$env:OUTSPIKE_SMOKE_MARKER_FILE`，避免污染开发者当前终端会话。
  3. **前置检查与版本号解析**：校验 `assets/icon.ico`、`rustup`、目标 triple（未安装则自动 `rustup target add $Target`），并从 `Cargo.toml` 的 `[workspace.package]` 解析 `version`（供安装器与产物命名共用）。
  4. **静态 CRT 编译**：
     ```powershell
     $env:RUSTFLAGS = "-C target-feature=+crt-static"
     cargo build --release --target $Target
     ```
     确认 `target\$Target\release\outspike.exe` 存在并输出文件大小（MB）。
  5. **首帧 GPU 冒烟检验（默认开启，无头 CI 可传 `-SkipSmoke`）**：
     - 创建临时目录 `$smokeDir` 与 `$markerFile = Join-Path $smokeDir "smoke.ok"`。
     - **正确的超时等待写法**（严禁同时传 `-Wait` 与超时等待）：
       ```powershell
       $proc = Start-Process -FilePath $exePath -PassThru
       $null = $proc.Handle  # Windows PowerShell 5.1 必加，否则 WaitForExit 后 ExitCode 可能为 $null
       if (-not $proc.WaitForExit(30000)) {
           try { $proc.Kill() } catch {}
           throw "Outspike smoke test timed out after 30s"
       }
       if ($proc.ExitCode -ne 0) {
           throw "Outspike smoke test exited with code $($proc.ExitCode)"
       }
       ```
     - 校验 `$markerFile` 存在且包含 `"OUTSPIKE_SMOKE_OK"`；在 `finally` 中清理临时目录。
  6. **打包便携版 ZIP**：
     - 将 `outspike.exe`、`LICENSE-MIT`、`LICENSE-APACHE`、`README.md` 复制到干净的临时 staging 目录，调用 `Compress-Archive -Path "$stageDir\*" -DestinationPath "dist\Outspike-$Target.zip" -Force`（必须传 `-Force` 支持重复打包覆盖）。
  7. **可选：构建标准安装器（`-BuildInstaller`）**：
     - 按顺序探测 `Get-Command ISCC.exe -ErrorAction SilentlyContinue`、`${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe`、`${env:ProgramFiles}\Inno Setup 6\ISCC.exe`。
     - 若显式传入 `-BuildInstaller` 但未找到 `ISCC.exe`，**必须直接报错失败**（禁止静默跳过，避免 Release CI 漏发 `Setup.exe`）。
     - 执行 `& $isccPath "/DMyAppVersion=$appVersion" "/DMyTarget=$Target" "scripts\windows\outspike.iss"` 生成 `dist\Outspike-$Target-Setup.exe`。
  8. **生成校验和**：使用 `Get-FileHash -Algorithm SHA256` 输出标准 `sha256sum` 格式的 `dist\Outspike-$Target.zip.sha256`（以及开启 `-BuildInstaller` 时的 `dist\Outspike-$Target-Setup.exe.sha256`）。

#### W3-2：新增 Inno Setup 安装脚本 `scripts/windows/outspike.iss`
- **为什么首选 Inno Setup**：
  - 相比 WiX（需要额外安装 .NET SDK 与维护复杂 XML 组件 GUID），Inno Setup 通过 `choco install innosetup -y` 即可在 10 秒内于 CI 安装完毕，脚本简洁且原生支持免管理员每用户安装（`%LOCALAPPDATA%\Programs\Outspike`）。
- **关键参数规范**：
  - 通过预处理器宏接收来自 `package-windows.ps1` 的版本号与目标三元组，避免与 `Cargo.toml` 漂移：
    ```iss
    #ifndef MyAppVersion
      #define MyAppVersion "0.1.0"
    #endif
    #ifndef MyTarget
      #define MyTarget "x86_64-pc-windows-msvc"
    #endif
    ```
  - `AppId={{<固定 UUID>}}`（后续版本升级保持同一 AppId 实现原地覆盖升级）
  - `AppName=Outspike` / `AppVersion={#MyAppVersion}`
  - `DefaultDirName={autopf}\Outspike` + `PrivilegesRequired=lowest` + `PrivilegesRequiredOverridesAllowed=dialog`
  - `SetupIconFile=..\..\assets\icon.ico`
  - `UninstallDisplayIcon={app}\outspike.exe`
  - `OutputDir=..\..\dist` / `OutputBaseFilename=Outspike-{#MyTarget}-Setup`
  - `Source: "..\..\target\{#MyTarget}\release\outspike.exe"; DestDir: "{app}"; Flags: ignoreversion`
  - 架构指令按 `{#MyTarget}` 切换（Inno Setup 6.3+ 支持 `x64compatible` / `arm64`；`x86_64` 用 `x64compatible`，`aarch64` 用 `arm64`）。
  - **语言包防踩坑规范**：标准 Inno Setup 6 安装目录 `compiler:Languages\` **不包含** `ChineseSimplified.isl`（属于非官方翻译）。v1 安装脚本默认仅声明：
    ```iss
    [Languages]
    Name: "english"; MessagesFile: "compiler:Default.isl"
    ```
    若后续需要中文安装界面，须将经过 Zero-Emoji 校验的 UTF-8 `ChineseSimplified.isl` 提交到 `scripts/windows/ChineseSimplified.isl` 并以相对路径引用，严禁引用不存在的 `compiler:Languages\ChineseSimplified.isl`。

#### W3-3：加固 `.github/workflows/ci.yml`
- **改动点**：
  1. 解决 Windows Git Bash 下 `OUTSPIKE_CONFIG_DIR="$(mktemp -d)"` 的 POSIX 路径转换隐患：
     - Windows runner 单独使用 `shell: pwsh`：
       ```yaml
       - name: Workspace Unit & Headless UI Tests (Windows)
         if: runner.os == 'Windows'
         shell: pwsh
         run: |
           $tmp = Join-Path $env:RUNNER_TEMP "outspike-ci-test"
           New-Item -ItemType Directory -Force -Path $tmp | Out-Null
           $env:OUTSPIKE_CONFIG_DIR = $tmp
           cargo test --workspace
       ```
     - macOS / Linux 继续使用 `shell: bash`（加 `if: runner.os != 'Windows'`）。
  2. 在 `zero-emoji-and-fmt` Job 中增加资源完整性检查：确认 `assets/icon.ico` 存在、非空且文件头前 4 字节为有效 ICO 魔数（`00 00 01 00`）。

#### W3-4：升级 `.github/workflows/release.yml`
- **改动点**：
  1. **显式安装 Inno Setup**：`windows-latest`（Windows Server 2025）已不再预装 `ISCC.exe`，必须在打包前新增安装步骤：
     ```yaml
     - name: Install Inno Setup
       shell: pwsh
       run: choco install innosetup -y --no-progress
     ```
  2. Windows Job 调用 `pwsh -File scripts/package-windows.ps1 -Target x86_64-pc-windows-msvc -SkipSmoke -BuildInstaller`（GitHub Actions `windows-latest` 为无交互桌面会话，CI 内传 `-SkipSmoke`，首帧 D3D11 冒烟放在真实桌面/VM 验收）。
  3. 无论是否为 `refs/tags/`（包括手动 `workflow_dispatch` 调试触发），统一追加 `actions/upload-artifact@v4` 上传 `dist/Outspike-x86_64-pc-windows-msvc*`，无需打正式 tag 即可在 Actions 页面一键下载 `.zip`、`Setup.exe` 与 `.sha256` 进行真机测试。
  4. 正式 tag 发布时，同步将 `.zip`、`Setup.exe` 与对应 `.sha256` 校验文件上传至 GitHub Release。
  5. **代码签名与 SmartScreen 路线（P2 进阶，预留钩子）**：
     - 未签名的 `.exe` 首次在他人 Windows 电脑运行会触发 Microsoft Defender SmartScreen 提示（点“更多信息 -> 仍要运行”可放行）。
     - 后续如需消除警告，可在 `release.yml` 预留签名钩子或接入微软 **Azure Trusted Signing**，对 `outspike.exe` 和 `Setup.exe` 执行 `signtool.exe sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256`。

#### W3-5：同步双语文档
- **改动文件**：`README.md`、`README.zh-CN.md`
- **补充内容**：
  - 环境准备补充 **Windows 10/11**：
    - `x86_64-pc-windows-msvc`：Visual Studio Build Tools（勾选 **Desktop development with C++** + **Windows 10/11 SDK**）与 `rustup`（自动锁定 `1.100.0`）；`ureq/rustls` 通过 `prebuilt-nasm` 编译无需额外安装 CMake 或 NASM。
    - `aarch64-pc-windows-msvc`（可选 ARM64 原生构建）：需在 Visual Studio Build Tools 中额外勾选 **C++ Clang Compiler for Windows**（`clang-cl`，供 `aws-lc-sys` 编译）。
  - 构建与打包补充 `pwsh -File scripts/package-windows.ps1` 用法（含 `-BuildInstaller` / `-SkipSmoke`）与产物路径（`.zip`、`Setup.exe`、`.sha256`）。
  - 隐私与本地数据目录补充 Windows 路径与凭据名：
    - 配置与 SQLite：`%APPDATA%\outspike\outspike\config\`
    - 封面缓存与日志：`%LOCALAPPDATA%\outspike\outspike\cache\`
    - API 密钥存储：Windows 凭据管理器 -> 通用凭据（目标名 `youtube_api_key.com.outspike.app`，用户名 `youtube_api_key`）

---

### 3.4 Milestone W4 (P1/P2)：四层验证体系与 Windows 真机验收清单

在合并 Windows 适配分支及对外发布前，必须逐项通过以下四层验证：

#### 第 1 层：跨平台静态与编译门禁（macOS 本地 + GitHub Actions 三平台矩阵）
- [ ] Zero-Emoji 全仓正则扫描零违规（含新增文档、脚本、注释）
- [ ] `cargo fmt --all -- --check` 零差异
- [ ] `assets/icon.ico` 魔数（`00 00 01 00`）校验通过
- [ ] `cargo tree -i gpui` 仅输出唯一 `gpui v0.3.0`，`cargo tree -i gpui-pre` 为空
- [ ] `windows-latest`、`macos-latest`、`ubuntu-22.04` 三平台 `cargo clippy --workspace --all-targets -- -D warnings` 全部零警告（`unsafe_code = "deny"`、`unwrap_used = "deny"`）
- [ ] Windows 静态 CRT 导入表检查确认不依赖 `VCRUNTIME140.dll` / `MSVCP140.dll`，且 `build.rs` 无 `CVT1100` 冲突

#### 第 2 层：单元测试与无头 GPUI UI 回归（Windows CI + 本机）
- [ ] `outspike-core` 全套单测通过，含新增的 `parse_wininet_proxy_server` / `parse_windows_reg_proxy_output` 全部边界用例（含非零 hex、防重复协议头、lossy 非 UTF-8 容错）
- [ ] `outspike-storage` 全套单测通过（SQLite WAL、隔离密钥、原子写入、下载目录解析、缩略图并发缓存、导出 CSV 带 UTF-8 BOM 且 JSON 无 BOM）
- [ ] `every_referenced_icon_name_in_workspace_loads_valid_svg` 100% 通过
- [ ] `tests/headless_ui_suite.rs` 在 Windows/macOS/Linux 三平台 100% 通过：
  - 占位符断言匹配各平台 `PRIMARY_MOD`；
  - `1120x640`（`1120x720`）与 `1440x900` 在 **`En` 与 `ZhCn`** 下顶栏控件高度严格等于 `30px`、`1440px` 搜索框保持 `396px`、`1120px` 搜索框 `>= 180px` 且最右侧控件无溢出。

#### 第 3 层：Windows 桌面首帧 D3D11 冒烟测试（真机或 Parallels / VMware / UTM 虚拟机）
在 PowerShell 执行（支持 PowerShell 5.1 / 7）：
```powershell
$smokeDir = Join-Path $env:TEMP "outspike-smoke-verify"
New-Item -ItemType Directory -Force -Path $smokeDir | Out-Null
$marker = Join-Path $smokeDir "smoke.ok"
try {
    $env:OUTSPIKE_SMOKE_TEST = "1"
    $env:OUTSPIKE_CONFIG_DIR = $smokeDir
    $env:OUTSPIKE_SMOKE_MARKER_FILE = $marker

    $proc = Start-Process -FilePath ".\target\x86_64-pc-windows-msvc\release\outspike.exe" -PassThru
    $null = $proc.Handle
    if (-not $proc.WaitForExit(30000)) { $proc.Kill(); throw "Timed out" }
    Write-Host "ExitCode=$($proc.ExitCode)"
    Get-Content $marker
} finally {
    Remove-Item Env:OUTSPIKE_SMOKE_TEST, Env:OUTSPIKE_CONFIG_DIR, Env:OUTSPIKE_SMOKE_MARKER_FILE -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $smokeDir -ErrorAction SilentlyContinue
}
```
- [ ] 进程退出码为 `0`
- [ ] `$marker` 文件存在且内容为 `OUTSPIKE_SMOKE_OK`
- [ ] 启动过程无黑色控制台弹窗闪现

#### 第 4 层：Windows 10/11 真机 / 虚拟机人工 QA 核查表

| 验收维度 | 具体操作与预期结果 | 通过标准 |
| :--- | :--- | :---: |
| **图标与窗口标题** | 查看 `outspike.exe` 文件图标、任务栏固定图标与悬停预览、Alt+Tab 切换器图标与标题 | 全部显示高清 Outspike 雷达图标，且任务栏/Alt+Tab 窗口标题显示 `"Outspike"`（非空字符串） |
| **窗口框架与交互隔离** | 点击右上角三键、悬停最大化（Win11 Snap Layouts）；拖动顶栏空白处与双击空白处；点击/双击/右键顶栏搜索框与全部 6 枚顶栏按钮 | 三键与分屏正常；拖拽/双击空白处正常；**点击按钮绝不卡死/误拖窗口，搜索框内双击选词不触发最大化，右键弹出文本菜单而非系统窗口菜单**；关闭主窗后任务管理器中 `outspike.exe` 彻底退出 |
| **高分屏、字体与窄屏** | 在 `100%`、`125%`、`150%`（1080p 笔记本重点测）、`200%` 缩放下切换 `EN / 简体中文` 与深色/浅色主题，并拖至最小尺寸 `1120x640` | 字体清晰锐利、中文无豆腐块；1080p@150% 底部状态栏不被任务栏遮挡；`1120px` 中英文顶栏零遮挡；`1440px` 搜索框保持全宽 |
| **快捷键与文案** | 逐一测试 `Ctrl+K`、`Ctrl+,`、`Ctrl+N`、`Ctrl+R`、`Ctrl+E`、`Ctrl+B`、`Ctrl+I`、`Ctrl+L`、`Ctrl+W`、`Ctrl+Q` | 按键全部生效；所有 Tooltip / 占位符 / 空态提示 / 设置页文案均显示 `Ctrl+` 与 `Windows Credential Manager` / `Windows 凭据管理器`，无残留 `Cmd+` 或 `Keychain/钥匙串` |
| **凭据持久化与日志目录** | 按 `Ctrl+,` 用 `Ctrl+V` 粘贴 API Key 并保存 -> 打开「控制面板 -> 凭据管理器 -> Windows 凭据」 -> 重启应用；点击设置页「打开日志目录」按钮 | 通用凭据可见 `youtube_api_key.com.outspike.app`（用户名 `youtube_api_key`），重启后自动读取，`settings.json` 无明文密钥；日志目录直接由资源管理器打开 |
| **三级代理持久化与穿透** | ① 显式填写 `http://127.0.0.1:7897` 保存并点 `Test Ping`；② 清空代理项点击 **Save**（确认顶栏变为 `Sys Proxy`/`系统代理` 且重启不回弹为 `:7897`），开启 Windows 系统代理点 `Test Ping`；③ 填 `none` 保存直连 | 三种模式均可正常持久化、按预期路由并反馈延迟毫秒数 |
| **核心业务闭环** | 扫描任一赛道 -> 封面落盘缓存 -> 四合一拆解台 -> 热评 -> 抓字幕（含本机 `yt-dlp.exe` 兜底与 `none` 直连测试） -> 复制 Prompt -> 外链打开 -> `Ctrl+E` 导出 CSV 并用 Windows Excel 双击打开 | 封面落盘 `%LOCALAPPDATA%\outspike\outspike\cache\thumbs`；`yt-dlp.exe` 无黑框闪屏；剪贴板与浏览器打开正常；CSV 写入 `Downloads` 且 **Windows Excel 双击直开中文无乱码** |
| **安装与卸载（Setup.exe）** | 运行 `Outspike-x86_64-pc-windows-msvc-Setup.exe` -> 从开始菜单启动 -> 从「设置 -> 应用」卸载 | 无需管理员权限即可完成每用户安装与干净卸载 |

> **Apple Silicon Mac 开发者的本地验证建议**：
> 若本机没有实体 Windows PC，可在 macOS 上使用 **Parallels Desktop**、**VMware Fusion**（个人免费）或 **UTM** 运行 Windows 11 ARM64 虚拟机：
> - 通过 GitHub Actions 手动运行 `Release` workflow 下载 `Outspike-x86_64-pc-windows-msvc.zip` / `Setup.exe`，直接在 Win11 ARM64 中通过 Prism 转译验证 `x86_64` 发布产物；
> - 若在虚拟机内本地编译原生 `aarch64-pc-windows-msvc`，请在 Visual Studio Build Tools 中除 C++ 工作负载外额外勾选 **`C++ Clang Compiler for Windows` (`clang-cl`)**（`aws-lc-sys` 编译 ARM64 Windows 必需）。

---

## 4. 文件改动清单一览

| 文件路径 | 操作类型 | 所属里程碑 | 改动摘要 |
| :--- | :---: | :---: | :--- |
| `scripts/generate-icons.py` | 修改 | W1 | 新增零依赖 PNG-in-ICO 编码器与通用重采样（含 `48x48`），输出 `assets/icon.ico` |
| `assets/icon.ico` | 新增 | W1 | 6 档分辨率（`16..256`）Windows 应用与任务栏图标 |
| `Cargo.toml` | 修改 | W1 | 新增 `[target.'cfg(windows)'.build-dependencies] winresource = "0.1"` |
| `build.rs` | 新增 | W1 | 仅在 Windows 目标下以 ID `"1"` 嵌入 `assets/icon.ico` 与版本信息（严禁嵌 manifest） |
| `src/main.rs` | 修改 | W1 | 新增 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` |
| `src/lib.rs` | 修改 | W1 / W2 | 增强 `OUTSPIKE_SMOKE_MARKER_FILE`、`title: Some("Outspike".into())`、`min_height=640px`、`OpenLogsFolder` 改用 `cx.open_with_system` |
| `crates/outspike-storage/src/settings.rs` | 修改 | W1 | `WindowGeometry::sanitized` 最小高度同步放宽至 `640.0` |
| `src/views/workspace.rs` | 修改 | W1 / W2 | 顶栏迁移至 `gpui_kit::component::TitleBar`、交互区加 `.occlude()` 防 `HTCAPTION` 劫持、修复搜索框弹性布局（`w(396) + flex_shrink + min_w(180)`）、`Cmd+` 文案平台化 |
| `crates/outspike-core/src/youtube_api.rs` | 修改 | W2 | 新增 Windows 注册表系统代理探测（`CREATE_NO_WINDOW` + `from_utf8_lossy` + 60s 缓存）与多格式纯函数解析器 |
| `crates/outspike-core/src/transcript.rs` | 修改 | W2 | `yt-dlp` 调用注入 `CREATE_NO_WINDOW`，且 `"none"` 代理时传 `--proxy ""` 强制直连 |
| `crates/outspike-core/src/i18n.rs` | 修改 | W2 | 新增 `PRIMARY_MOD` 与平台感知 `search_placeholder` |
| `crates/outspike-core/tests/core_suite.rs` | 修改 | W2 | 补充 Windows WinINET / `reg query` 代理输出解析 7+ 组单元测试 |
| `crates/outspike-storage/src/exporter.rs` | 修改 | W2 | CSV 导出落盘前置 UTF-8 BOM（`\u{FEFF}`）兼容 Windows Excel |
| `crates/outspike-storage/tests/storage_suite.rs` | 修改 | W2 | 补充 CSV UTF-8 BOM 与 JSON 无 BOM 断言 |
| `src/dialogs/settings_dialog.rs` | 修改 | W2 | 修复空代理保存被回写为 `:7897`；密钥状态双分支与保存按钮文案平台化；新增「打开日志目录」按钮（调用 `cx.open_with_system`） |
| `src/views/inspector.rs`、`src/views/radar_grid.rs`、`src/states/app_store.rs` | 修改 | W2 | 消除全部面向用户文案中的硬编码 `Cmd+` 与 `系统钥匙串` |
| `tests/headless_ui_suite.rs` | 修改 | W1 / W2 | 修复 3 处硬编码 `(Cmd+K)` 断言，补充 `1120x640` & `1440x900` 中英文双语顶栏几何回归测试 |
| `scripts/package-windows.ps1` | 新增 | W3 | Windows 一键静态 CRT 编译、`WaitForExit(30000)` + `.Handle` 冒烟、环境恢复、`-Force` ZIP 打包、Inno Setup 探测/构建与 SHA256 生成 |
| `scripts/windows/outspike.iss` | 新增 | W3 | Inno Setup 64 位免管理员安装器脚本（支持 `/DMyAppVersion` 与 `/DMyTarget` 参数化，默认 `Default.isl`） |
| `.github/workflows/ci.yml` | 修改 | W3 | 修复 Windows `OUTSPIKE_CONFIG_DIR` PowerShell 路径生成并增加 `icon.ico` 魔数校验 |
| `.github/workflows/release.yml` | 修改 | W3 | 显式 `choco install innosetup -y`，接入 `package-windows.ps1 -BuildInstaller -SkipSmoke`、`upload-artifact` 与安装器/校验和发布 |
| `README.md`、`README.zh-CN.md` | 修改 | W3 | 补充 Windows 环境准备（含 ARM64 `clang-cl` 说明）、构建打包命令、本地数据目录与凭据管理器目标名说明 |

---

## 5. 可直接复用的解耦执行提示词 (`Windows Session Prompts`)

以下提示词可直接复制到新的开发会话中分阶段执行（也可在单次会话内按 W1 -> W2 -> W3 顺序一次完成）。

### 会话 W1+W2 提示词：核心桌面体验与 Windows 系统集成适配

```markdown
请在 `outspike` 仓库内严格按 `docs/WINDOWS_ADAPTATION_SPEC.md` (v1.1.0) 完成 **Milestone W1（P0 窗口框架、无黑框、图标嵌入）与 Milestone W2（P1 系统代理探测、子进程静默、Excel CSV BOM、跨平台文案与日志入口）** 的全部代码落地与本地验证。

【必读契约】
1. 精读 `docs/WINDOWS_ADAPTATION_SPEC.md` 第 2 章（`WIN-BC-01` ~ `WIN-BC-08`）与第 3.1 / 3.2 节。
2. 严守工程红线：`unsafe_code = "deny"`、`unwrap_used = "deny"`、全仓 Zero-Emoji、`gpui = "=0.3.0"` 单一依赖树、`build.rs` 严禁嵌入第二个 manifest 且图标资源 ID 必须为 `"1"`。
3. 严守 Windows `TitleBar` 交互红线：所有顶栏交互控件与 `topbar-quick-search` 容器必须加 `.occlude()` 阻断 `TitleBar` 背后的 `WindowControlArea::Drag`（防止 `WM_NCLBUTTONDOWN(HTCAPTION)` 劫持点击/搜索框选字），同时保留 `window.prevent_default()`；搜索框使用 `.w(px(396.0)).flex_shrink().min_w(px(180.0))` 配 `.flex_1().min_w_0()` 两侧 spacer，严禁三兄弟同写 `.flex_1()`。

【交付清单】
1. 升级 `scripts/generate-icons.py` 支持零依赖 PNG-in-ICO 输出 6 档分辨率（`16/32/48/64/128/256`，正确支持非 2 的幂次 `48x48` 缩放），生成并提交 `assets/icon.ico`。
2. 在 `Cargo.toml` 增加 `[target.'cfg(windows)'.build-dependencies] winresource = "0.1"`，新增根目录 `build.rs`（仅 Windows 编译期调用 `set_icon_with_id("assets/icon.ico", "1")` 与版本元数据）。
3. 更新 `src/main.rs` 添加 Release `windows_subsystem = "windows"`；更新 `src/lib.rs` 设置 `TitlebarOptions.title = Some("Outspike".into())`、将最小窗口高度放宽至 `640px`（同步更新 `settings.rs`）、补齐 `OUTSPIKE_SMOKE_MARKER_FILE` 写入，并让 `OpenLogsFolder` 在非隔离环境下调用 GPUI 原生 `cx.open_with_system(&logs_dir)`（无需添加冗余 `on_window_closed`，GPUI `QuitMode::Default` 已自动处理非 macOS 关窗退出）。
4. 将 `src/views/workspace.rs` 的自定义顶栏迁移到 `gpui_kit::component::TitleBar`，移除手写拖窗与非 macOS `zoom_window()` 逻辑，为交互控件和搜索框加 `.occlude()` 与弹性布局，保持既有控件 ID 与 `30px` 高度不变。
5. 在 `crates/outspike-core/src/youtube_api.rs` 实现 `parse_wininet_proxy_server`、`parse_windows_reg_proxy_output` 及 `CREATE_NO_WINDOW` + `String::from_utf8_lossy` 静默探测（支持非零 hex、防重复协议头）；修复 `src/dialogs/settings_dialog.rs` 允许保存空代理 `""` 以启用系统代理自动探测，并在本地缓存卡片新增「打开日志目录」按钮；在 `transcript.rs` 为 `yt-dlp` 注入 `CREATE_NO_WINDOW` 且 `"none"` 时传 `--proxy ""`；在 `core_suite.rs` 补全 7+ 组代理单测。
6. 在 `crates/outspike-storage/src/exporter.rs` 为 `ExportFormat::Csv` 前置 UTF-8 BOM（`\u{FEFF}`），并在 `storage_suite.rs` 补充 BOM 断言。
7. 消除 `i18n.rs`、`workspace.rs`、`inspector.rs`、`radar_grid.rs`（含 `L866` `系统钥匙串`）、`app_store.rs`、`settings_dialog.rs`（含已存与未存双分支及保存按钮）中全部硬编码 `Cmd+` 与 `Keychain/钥匙串` 用户文案，改用 `PRIMARY_MOD` 与平台感知密钥库名称。
8. 更新 `tests/headless_ui_suite.rs` 中 3 处硬编码 `(Cmd+K)` 占位符断言，并补充 `1120x640` 与 `1440x900` 在 `En` / `ZhCn` 双语下的顶栏几何回归测试（验证 `1440px` 搜索框保持 `396px`、`1120px` 无溢出）。

【出站硬门禁】
1. `cargo fmt --all -- --check` 零差异。
2. `cargo clippy --workspace --all-targets -- -D warnings` 零警告。
3. `OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace` 100% 通过。
4. `cargo tree -i gpui | grep -E "^gpui "` 仅输出 `gpui v0.3.0`。
5. 执行 Zero-Emoji 正则扫描确认全仓 0 违规。
```

### 会话 W3 提示词：Windows 打包脚本、Inno Setup 安装器、CI/Release 升级与文档同步

```markdown
请在 `outspike` 仓库内按 `docs/WINDOWS_ADAPTATION_SPEC.md` (v1.1.0) 第 3.3 节完成 **Milestone W3（Windows 打包流水线、Inno Setup 安装器、CI/Release 升级与双语文档同步）**。

【交付清单】
1. 新增 `scripts/package-windows.ps1`（兼容 PS 5.1 与 PS 7）：
   - 支持 `-Target`、`-SkipSmoke`、`-BuildInstaller`；
   - 每次外部命令（`rustup` / `cargo` / `ISCC.exe`）后显式校验 `$LASTEXITCODE`；
   - 使用 `try / finally` 备份并恢复 `$env:RUSTFLAGS` 与 `$env:OUTSPIKE_SMOKE_*` 环境变量；
   - 首帧冒烟去掉 `-Wait`，先读取 `$null = $proc.Handle` 再用 `$proc.WaitForExit(30000)` 实现 30 秒超时保护；
   - 使用干净 staging 目录 + `Compress-Archive -Force` 输出 `.zip`；
   - 探测 `PATH` 与 `C:\Program Files (x86)\Inno Setup 6\ISCC.exe`，显式传 `-BuildInstaller` 但找不到 `ISCC.exe` 时直接报错失败；从 `Cargo.toml` 提取版本号并通过 `/DMyAppVersion=` 与 `/DMyTarget=` 传给 `ISCC.exe`；输出 `.sha256` 校验文件。
2. 新增 `scripts/windows/outspike.iss`：支持免管理员每用户安装（`PrivilegesRequired=lowest`）、绑定 `assets/icon.ico`、参数化版本号/目标架构、原地升级；`[Languages]` 默认仅用 `compiler:Default.isl`（不引用标准安装包缺失的 `compiler:Languages\ChineseSimplified.isl`）。
3. 更新 `.github/workflows/ci.yml`：Windows 测试步骤切换为 `shell: pwsh` 使用 `$env:RUNNER_TEMP` 构造合法 Windows 路径，并在 `zero-emoji-and-fmt` 中新增 `assets/icon.ico` 文件头魔数（`00 00 01 00`）检查。
4. 更新 `.github/workflows/release.yml`：Windows Job 先执行 `choco install innosetup -y --no-progress` 安装 Inno Setup，再调用 `scripts/package-windows.ps1 -Target x86_64-pc-windows-msvc -BuildInstaller -SkipSmoke`；在 `workflow_dispatch` 与 `tags` 下均通过 `actions/upload-artifact@v4` 上传产物，并在 tag 发布时同步上传 `.zip`、`Setup.exe` 与 `.sha256`。
5. 同步更新 `README.md` 与 `README.zh-CN.md` 的 Windows 环境准备（注明 `aarch64-pc-windows-msvc` 需额外勾选 `C++ Clang Compiler for Windows`）、构建打包命令、本地数据目录与 Windows 凭据管理器目标名（`youtube_api_key.com.outspike.app`）。

【出站硬门禁】
1. 全仓 Zero-Emoji 正则扫描 0 违规。
2. 校验 `.github/workflows/ci.yml` 与 `.github/workflows/release.yml` YAML 语法合法。
3. `cargo test --workspace` 与 `cargo clippy --workspace --all-targets -- -D warnings` 保持 100% 通过。
```
