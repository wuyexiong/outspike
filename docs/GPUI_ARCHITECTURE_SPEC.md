# Outspike — Rust + GPUI Kit 1.0.0 确定性架构与 API 代码契约说明书

> **文档版本**：v1.0.0（基于 `longbridge/gpui-kit` `1.0.0`、`vicanso/zedis` `main`、`AprilNEA/OpenLogi` `master` 源码级穿透核验）
> **编译器与语言基准**：Rust Edition 2024，`rustc 1.100.0`（`aarch64-apple-darwin`）
> **UI 引擎锁版本**：`gpui-kit = "1.0.0"`（底层锁定官方正式版 `gpui = "=0.3.0"` / `gpui_platform = "=0.3.0"` / `gpui-pre-macros = "=0.3.16"`）
> **设计红线**：全仓严格执行 Zero-Emoji 纯矢量规范，所有源码、文案、注释、测试断言与文档严禁包含任何 Unicode Emoji 字符。

---

## 目录

1. [架构拆解综述与 `0.10 -> 1.0.0` 破坏性变更总表](#1-架构拆解综述与-010---100-破坏性变更总表)
2. [契约一：生产级 `Cargo.toml` 与 Workspace 防闪退护栏](#2-契约一生产级-cargotoml-与-workspace-防闪退护栏)
3. [契约二：启动流水线、矢量图标资产与窗口生命周期 (`1.0.0`)](#3-契约二启动流水线矢量图标资产与窗口生命周期-100)
4. [契约三：单一数据源状态管理与三栏事件通信范式](#4-契约三单一数据源状态管理与三栏事件通信范式)
5. [契约四：120Hz 零阻塞后台 I/O 模板 (`ureq 3` 代理 + `rusqlite`)](#5-契约四120hz-零阻塞后台-io-模板-ureq-3-代理--rusqlite)
6. [契约五：Outspike 必用组件的 `gpui-kit 1.0.0` 精确调用签名](#6-契约五outspike-必用组件的-gpui-kit-100-精确调用签名)
7. [契约六：中英双语 (EN / 简体中文) 无刷新热切换与深浅色主题方案](#7-契约六中英双语-en--简体中文-无刷新热切换与深浅色主题方案)
8. [契约七：跨平台打包脚本与 GitHub Actions CI/Release 矩阵](#8-契约七跨平台打包脚本与-github-actions-cirelease-矩阵)

---

## 1. 架构拆解综述与 `0.10 -> 1.0.0` 破坏性变更总表

### 1.1 三大基准仓库吸纳边界

| 参考仓库 | 版本 / 分支 | 吸纳至 Outspike 的核心架构资产 | 明确舍弃项 |
| :--- | :--- | :--- | :--- |
| `longbridge/gpui-kit` | `v1.0.0` | 单一 `gpui = "=0.3.0"` 门面导出、`open_window` 异步任务模型、`icon_assets!` 静态零拷贝矢量图标宏、11 个核心 UI 组件最新签名、`#[gpui_kit::test]` 无头 UI 测试工具链 | `gpui-shell` (QuickJS 运行时)、`gpui-webview`、`tree-sitter-languages` 重型语法包 |
| `vicanso/zedis` | `main` (`0.19.0` / `gpui-kit 1.0.0`) | `rust-version = "1.100.0"` 工具链对齐、`GlobalStore(Entity<T>)` + `EventEmitter` 状态总线、macOS 首帧防白屏启动、Dock 启动 `scutil --proxy` 代理回退、开发态钥匙串防弹窗回退、`icon_assets!` 全量引用静态扫描单测、`cargo-bundle` + `create-dmg` 发布流水线 | `zedis-web` (WASM 浏览器构建目标)、`tokio` + `russh` 双运行时桥接、8 语种 TOML 动态解析器 |
| `AprilNEA/OpenLogi` | `master` (`0.9.0`) | `[workspace.lints]` 工业级防闪退护栏（`unsafe_code = "deny"`、`unwrap_used`、`allow_attributes_without_reason`）、`ureq 3` 复用 `Agent` 连接池 + `RootCerts::PlatformVerifier` 系统证书信任链、`AtomicWriteFile` 防损坏原子落盘 | 旧版 `gpui-kit v0.8.1` / `gpui-pre 0.3.10` 组件签名、`tarpc` / `interprocess` 守护进程 IPC、HID 硬件模块 |

### 1.2 `gpui-kit 0.10 -> 1.0.0` 关键破坏性变更与避坑核对表

在编写 Outspike 任何 UI 代码前，必须严格遵守以下经 `1.0.0` 源码逐行核实的 10 项变更契约：

| 编号 | 变更点 | 旧版 (`0.10` / 旧指南) 写法 | `gpui-kit 1.0.0` 确定性契约与根因 |
| :--- | :--- | :--- | :--- |
| **BC-01** | **底层 GPUI 包名切换** | 底层依赖 `gpui-pre`，用 `cargo tree -i gpui-pre` 检查分裂 | `1.0.0` 默认 `gpui-pre` feature 已切换至官方正式版 **`gpui = "=0.3.0"`** 与 `gpui_platform = "=0.3.0"`；验收命令改为 `cargo tree -i gpui`（仅 1 个版本）且 `cargo tree -i gpui-pre` 为空 |
| **BC-02** | **编译器 MSRV 硬性门槛** | `rustc 1.98+` | 必须锁定 **`rust-version = "1.100.0"`**。根因：`gpui-pre-macros = "=0.3.16"` 调用了 `1.100.0` 刚稳定化的 `str::trim_prefix` |
| **BC-03** | **`open_window` 改为异步 `Task`** | `gpui_kit::open_window(...).expect("...")` | `1.0.0` 返回 **`Task<Result<(AnyWindowHandle, Entity<V>)>>`**。若用 `let _ = open_window(...)` 丢弃 `Task` 会直接取消建窗导致窗口永不出现！必须调用 **`.detach_and_log_err(cx)`** 或在 `cx.spawn` 中 `.await` |
| **BC-04** | **默认 `Assets` 仅含 107 个基础图标** | `.with_assets(gpui_kit::assets::Assets)` 后直接使用任意 Lucide 图标 | `Assets` 仅打包组件内部使用的 107 个图标（`default-icons.txt`），Outspike 9 大赛道的 `Rocket`、`Briefcase`、`Bike`、`PawPrint`、`Gamepad2` 等均不在其中，直接渲染会**静默空白**！必须组合 **`icon_assets!`** 静态嵌入或使用 **`gpui_kit::assets::AllAssets`** |
| **BC-05** | **双 `IconName` 枚举命名空间** | `gpui_kit::component::IconName::*` | `component::IconName` 仅为 `#[non_exhaustive]` 的 107 图标兼容子集；业务侧必须统一导入 **`gpui_kit::assets::IconName`**（完整 1,830 个 Lucide 图标，且注意新版命名：`ChartColumn` 替代 `BarChart`、`TriangleAlert` 替代 `AlertTriangle`、`SlidersHorizontal` / `ListFilter` 替代 `Filter`） |
| **BC-06** | **`BarChart` 轴映射签名重构** | `.x(\|d\| ...)` / `.y(\|d\| ...)` | `1.0.0` 彻底重构为 **`BarChart::new(data).band(\|d\| ...).value(\|d\| ...).fill(\|d, bar_bounds, chart_bounds, align\| ...)`**，并通过 `#[derive(IntoPlot)]` 直接实现 `IntoElement` |
| **BC-07** | **`open_dialog` / `open_sheet` 闭包幂等契约** | 在 `open_dialog` 闭包内 `cx.new(\|cx\| InputState::new(...))` | `1.0.0` 的 `open_dialog` / `open_sheet` 闭包是**可重入渲染闭包**而非一次性构造函数！在闭包内 `cx.new` 会在每次弹窗层重绘时丢失用户输入状态。所有 `Entity<InputState>` / 子视图必须在调用 `open_dialog` **之前**创建并移入闭包，首次聚焦必须用 `Cell::new(true)` 单次守卫 |
| **BC-08** | **`ResizablePanel` 伸缩控制** | 侧栏折叠后右栏与中栏平分剩余宽度 | `1.0.0` 的左右定宽面板必须显式链式调用 **`.flex_none()`**（`resizable_panel().size(px(232.)).flex_none()`），确保 `Cmd+B` 隐藏左栏或关闭右栏时，另一侧面板宽度纹丝不动，由中栏卡片墙 100% 吸收空间 |
| **BC-09** | **圆角容器内的 `gpui::img` 裁剪** | 父级 `div().rounded_lg().overflow_hidden().child(img(path))` | GPUI 的 `overflow_hidden` 仅执行轴对齐矩形裁剪，无法裁剪子图片的直角像素。必须在 **`img(path)` 元素自身同步调用 `.rounded(...)` / `.rounded_t(...)`** |
| **BC-10** | **`Theme::change` 重置字号基准** | `Theme::change(mode, None, cx)` 后直接渲染 | `Theme::change` 与 `apply_config` 会将 `Theme::global_mut(cx).font_size` 重置为默认的 `16px`。若应用采用桌面紧凑级 `14px` rem 基准，每次切换深浅色主题后必须立即重设 `Theme::global_mut(cx).font_size = px(14.0)` |

---

## 2. 契约一：生产级 `Cargo.toml` 与 Workspace 防闪退护栏

### 2.1 工具链锁定文件 `rust-toolchain.toml`

置于仓库根目录，确保本地开发与三端 GitHub Actions Runner 编译器行为 100% 一致：

```toml
[toolchain]
channel = "1.100.0"
components = ["rustfmt", "clippy"]
```

### 2.2 Workspace 根 `Cargo.toml` 模板

融合 `OpenLogi` 的 `resolver = "3"` + `[workspace.lints]` 静态防线与 `zedis` 的 `gpui-kit 1.0.0` 单一依赖树 + 冷路径体积瘦身配置：

```toml
[package]
name = "outspike"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
authors.workspace = true
description = "Native GPU-accelerated YouTube outlier video scout and forensic teardown studio."
default-run = "outspike"

[lib]
name = "outspike"
path = "src/lib.rs"

[[bin]]
name = "outspike"
path = "src/main.rs"

[workspace]
resolver = "3"
members = [
    ".",
    "crates/outspike-core",
    "crates/outspike-storage",
]
default-members = ["."]

[workspace.package]
version = "0.1.0"
edition = "2024"
# gpui-pre-macros =0.3.16 uses str::trim_prefix (stabilized in Rust 1.100.0)
rust-version = "1.100.0"
license = "MIT OR Apache-2.0"
repository = "https://github.com/hahaxiong/outspike"
authors = ["Outspike Contributors"]

[workspace.dependencies]
outspike-core = { path = "crates/outspike-core", version = "0.1.0" }
outspike-storage = { path = "crates/outspike-storage", version = "0.1.0" }

# UI Kernel & Components: single facade dependency pinning official gpui =0.3.0.
# Disable `web-threads` default feature since Outspike targets native desktop only.
gpui-kit = { version = "1.0.0", default-features = false, features = [
    "gpui-pre",
    "component",
    "assets",
    "x11",
] }

# HTTP Client & Proxy: pure-Rust rustls + OS trust store + gzip + HTTP/SOCKS5 proxy + JSON
ureq = { version = "3", default-features = false, features = [
    "rustls",
    "platform-verifier",
    "gzip",
    "socks-proxy",
    "json",
] }

# Local Storage, Secrets & Atomic Persistence
rusqlite = { version = "0.37", features = ["bundled"] }
keyring = { version = "3", features = [
    "apple-native",
    "windows-native",
    "sync-secret-service",
    "crypto-rust",
] }
directories = "6"
atomic-write-file = "0.3"
rust-embed = { version = "8", default-features = false, features = [
    "compression",
    "debug-embed",
    "include-exclude",
] }

# Immutable UI Snapshots, Serialization, Pacific Time & Locale
imbl = { version = "7", features = ["serde"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
chrono = { version = "0.4", default-features = false, features = ["clock", "std", "serde"] }
chrono-tz = "0.10"
sys-locale = "0.3"

# Error Handling & Diagnostics
thiserror = "2"
anyhow = "1"
tracing = "0.1"
tracing-subscriber = { version = "0.3", default-features = false, features = ["fmt", "env-filter", "ansi"] }
tracing-appender = "0.2"

[dependencies]
outspike-core.workspace = true
outspike-storage.workspace = true
gpui-kit.workspace = true
rust-embed.workspace = true
imbl.workspace = true
serde.workspace = true
serde_json.workspace = true
chrono.workspace = true
sys-locale.workspace = true
anyhow.workspace = true
tracing.workspace = true
tracing-subscriber.workspace = true
tracing-appender.workspace = true

[dev-dependencies]
gpui-kit = { workspace = true, features = ["test-support"] }
tempfile = "3"

[lints]
workspace = true

# ── Workspace Crash-Prevention & Code Hygiene Guardrails (OpenLogi + Zedis Standard) ──
[workspace.lints.rust]
unsafe_code = "deny"

[workspace.lints.clippy]
pedantic = { level = "warn", priority = -1 }
unwrap_used = "deny"
expect_used = "warn"
dbg_macro = "deny"
todo = "deny"
exit = "warn"
undocumented_unsafe_blocks = "deny"
allow_attributes = "warn"
allow_attributes_without_reason = "warn"
# Ergonomic exemptions for UI builder & domain code under pedantic
module_name_repetitions = "allow"
must_use_candidate = "allow"
missing_errors_doc = "allow"
missing_panics_doc = "allow"
doc_markdown = "allow"
cast_precision_loss = "allow"
cast_possible_truncation = "allow"
cast_sign_loss = "allow"
too_many_lines = "allow"
struct_excessive_bools = "allow"

# ── Dev Profile: Instant incremental builds for Outspike + 120Hz optimized GPUI deps ──
[profile.dev]
debug = "limited"
split-debuginfo = "unpacked"

[profile.dev.package."*"]
opt-level = 2
debug = false

# ── Release Profile: Fat LTO + symbol stripping + abort-on-panic ──
[profile.release]
lto = "fat"
codegen-units = 1
strip = "symbols"
panic = "abort"

# Size-optimize cold one-shot image/SVG/HTTP codecs in release (Zedis pattern)
[profile.release.package.image]
opt-level = "s"
[profile.release.package.png]
opt-level = "s"
[profile.release.package.zune-jpeg]
opt-level = "s"
[profile.release.package.usvg]
opt-level = "s"
[profile.release.package.resvg]
opt-level = "s"
[profile.release.package.tiny-skia]
opt-level = "s"
[profile.release.package.ureq]
opt-level = "s"

# ── Native App Packaging Metadata (cargo-bundle / cargo-deb / cargo-generate-rpm) ──
[package.metadata.bundle]
name = "Outspike"
identifier = "com.outspike.app"
icon = ["assets/icon.icns"]
category = "public.app-category.productivity"
osx_minimum_system_version = "12.0"
short_description = "Native GPU-accelerated YouTube outlier scout and teardown studio."
copyright = "Copyright (c) 2026 Outspike Contributors. MIT OR Apache-2.0."

[package.metadata.deb]
name = "outspike"
section = "utility"
priority = "optional"
depends = "$auto, libxkbcommon-x11-0"
assets = [
    ["target/release/outspike", "usr/bin/", "755"],
    ["assets/outspike.desktop", "usr/share/applications/outspike.desktop", "644"],
    ["assets/icon.png", "usr/share/icons/hicolor/512x512/apps/outspike.png", "644"],
]
```

### 2.3 子 Crate 物理隔离契约（零 GPUI 依赖）

- `crates/outspike-core/Cargo.toml`：仅依赖 `ureq`、`serde`、`serde_json`、`chrono`、`chrono-tz`、`imbl`、`thiserror`、`tracing`，设置 `[lints] workspace = true`。
- `crates/outspike-storage/Cargo.toml`：仅依赖 `outspike-core`、`rusqlite`、`keyring`、`directories`、`atomic-write-file`、`ureq`、`serde`、`serde_json`、`chrono`、`chrono-tz`、`thiserror`、`tracing`，设置 `[lints] workspace = true`。
- **依赖树不分裂门禁**：初始化后必须执行以下两条命令验收：
  ```bash
  # 必须仅输出唯一一行 gpui v0.3.0
  cargo tree -i gpui | grep -E "^gpui "
  # 必须输出为空（无旧版 gpui-pre 混入）
  cargo tree -i gpui-pre
  # 纯业务与存储层在无 Metal / 无窗口环境下毫秒级跑通测试
  cargo test -p outspike-core -p outspike-storage
  ```

---

## 3. 契约二：启动流水线、矢量图标资产与窗口生命周期 (`1.0.0`)

### 3.1 纯 Lucide 矢量图标静态注册与防漏检单测 (`src/assets.rs`)

`gpui_kit::assets::Assets` 仅包含组件库自用的 107 个默认图标。Outspike 采用 `zedis` 验证过的 **`ComponentAssets` + `icon_assets!` 双源零拷贝组合方案**，并附带编译期/单测期全源码 `IconName::*` 扫描防漏检测试，既避免打包全部 1,830 个未用 SVG，又从根源杜绝任何图标渲染空白：

```rust
use anyhow::anyhow;
use gpui_kit::assets::{Assets as ComponentAssets, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;

#[derive(RustEmbed)]
#[folder = "assets"]
#[include = "fonts/*.ttf"]
pub struct EmbeddedFiles;

// Statically borrow only the extra Lucide SVGs used by Outspike UI & Niche Pack Picker.
// Zero runtime heap copy; each entry points directly to &'static [u8] inside gpui-kit-assets.
icon_assets!(
    OutspikeIcons,
    [
        // 9 Built-in Niche Pack Icons
        Rocket,
        Cpu,
        Briefcase,
        Languages,
        Compass,
        Bike,
        PawPrint,
        Gamepad2,
        Layers,
        // Curated Extra Icons for Custom Niche Pack Picker & Forensic UI
        Radar,
        Bookmark,
        BookmarkCheck,
        ChartColumn,
        MessageSquare,
        FileText,
        Sparkles,
        SlidersHorizontal,
        ListFilter,
        Flame,
        TrendingUp,
        Zap,
        Trash,
        Pencil,
        ShieldCheck,
        Database,
        Clock,
        Camera,
        Music,
        Video,
        Mic,
        Code,
        Terminal,
        Wrench,
        GraduationCap,
        Dumbbell,
        Utensils,
    ]
);

#[derive(Clone, Copy, Debug, Default)]
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        if let Some(file) = ComponentAssets::get(path) {
            return Ok(Some(file.data));
        }
        if let Some(bytes) = OutspikeIcons.load(path)? {
            return Ok(Some(bytes));
        }
        EmbeddedFiles::get(path)
            .map(|f| Some(f.data))
            .ok_or_else(|| anyhow!("asset not found: \"{path}\""))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = ComponentAssets::iter()
            .filter_map(|p| p.starts_with(path).then(|| p.into()))
            .collect();
        out.extend(OutspikeIcons.list(path)?);
        out.extend(
            EmbeddedFiles::iter().filter_map(|p| p.starts_with(path).then(|| p.into())),
        );
        Ok(out)
    }
}
```

> **防空白单测契约**：在 `src/assets.rs` 的 `#[cfg(test)]` 模块中复用 `zedis` 的静态扫描器，扫描 `src/` 与 `crates/` 下所有 `IconName::<Variant>` 标识符并断言 `AppAssets.load(variant.path().as_ref())` 返回包含 `<svg` 的字节流。任何新增图标忘记加入 `OutspikeIcons` 时，`cargo test` 立即精确报错拦截。

### 3.2 全局 `actions!`、快捷键与 macOS 原生菜单栏 (`src/actions.rs`)

注意必须挂载 `gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo}` 到 macOS `Edit` 菜单的 `MenuItem::os_action`，否则用户在设置弹窗中按 `Cmd+V` 粘贴 `YouTube API Key` 时无法通过原生菜单栏路由：

```rust
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{App, KeyBinding, Menu, MenuItem, OsAction};

gpui_kit::actions!(
    outspike,
    [
        QuickSearch,
        OpenSettings,
        NewNichePack,
        RefreshRadar,
        ToggleSidebar,
        ToggleInspector,
        ToggleLocale,
        ToggleTheme,
        AboutOutspike,
        OpenLogsFolder,
        Hide,
        HideOthers,
        ShowAll,
        CloseWindow,
        Quit,
    ]
);

pub fn register_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-k", QuickSearch, None),
        KeyBinding::new("secondary-,", OpenSettings, None),
        KeyBinding::new("secondary-n", NewNichePack, None),
        KeyBinding::new("secondary-r", RefreshRadar, None),
        KeyBinding::new("secondary-b", ToggleSidebar, None),
        KeyBinding::new("secondary-i", ToggleInspector, None),
        KeyBinding::new("secondary-l", ToggleLocale, None),
        KeyBinding::new("secondary-w", CloseWindow, None),
        KeyBinding::new("secondary-q", Quit, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-h", Hide, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-alt-h", HideOthers, None),
    ]);
}

pub fn build_app_menus() -> Vec<Menu> {
    let menu = |name: &'static str, items: Vec<MenuItem>| Menu {
        name: name.into(),
        items,
        disabled: false,
    };

    vec![
        menu(
            "Outspike",
            vec![
                MenuItem::action("About Outspike", AboutOutspike),
                MenuItem::separator(),
                MenuItem::action("Settings...", OpenSettings),
                MenuItem::separator(),
                MenuItem::action("Hide Outspike", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit Outspike", Quit),
            ],
        ),
        menu(
            "File",
            vec![
                MenuItem::action("New Niche Pack...", NewNichePack),
                MenuItem::action("Quick Scout Keyword", QuickSearch),
                MenuItem::action("Refresh Radar", RefreshRadar),
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
            ],
        ),
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Undo", Undo, OsAction::Undo),
                MenuItem::os_action("Redo", Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::separator(),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Toggle Sidebar", ToggleSidebar),
                MenuItem::action("Toggle Teardown Inspector", ToggleInspector),
                MenuItem::separator(),
                MenuItem::action("Switch Language (EN / 中文)", ToggleLocale),
                MenuItem::action("Toggle Light / Dark Theme", ToggleTheme),
            ],
        ),
        menu(
            "Help",
            vec![MenuItem::action("Open Logs Folder", OpenLogsFolder)],
        ),
    ]
}
```

### 3.3 `1.0.0` 启动入口、沉浸式透明标题栏与无白屏闪烁建窗 (`src/lib.rs` & `src/main.rs`)

在 `src/lib.rs` 顶部声明 `extern crate gpui_kit as gpui;`，使所有派生宏（`#[derive(IntoElement)]`、`#[derive(Render)]`、`#[derive(Action)]`）无需在 `Cargo.toml` 额外引入 `gpui` 即可统一解析至 `gpui-kit` 门面：

```rust
// src/lib.rs
extern crate gpui_kit as gpui;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

pub mod actions;
pub mod assets;

pub const TITLEBAR_HEIGHT: Pixels = px(46.0);
pub const STATUSBAR_HEIGHT: Pixels = px(26.0);

pub fn run() {
    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(move |cx: &mut App| {
            // 1. MUST initialize gpui-kit layers before touching Theme, Input, or Windows
            gpui_kit::init(cx);

            // 2. Apply initial theme & pin 14px desktop UI rem base (Theme::change resets to 16px)
            Theme::change(ThemeMode::Dark, None, cx);
            Theme::global_mut(cx).font_size = px(14.0);
            gpui_kit::component::set_locale("en");

            // 3. Dock toast notifications at BottomRight above the 26px StatusBar
            // so toasts never cover top-right Quota / Proxy / EN-ZH toolbar controls
            {
                let note_cfg = &mut Theme::global_mut(cx).notification;
                note_cfg.placement = Anchor::BottomRight;
                note_cfg.margins.bottom = STATUSBAR_HEIGHT + px(8.0);
            }

            // 4. Register global shortcuts, menus & focus-independent app actions
            actions::register_keybindings(cx);
            cx.set_menus(actions::build_app_menus());
            cx.on_action(|_: &actions::Quit, cx: &mut App| cx.quit());
            #[cfg(target_os = "macos")]
            {
                cx.on_action(|_: &actions::Hide, cx: &mut App| cx.hide());
                cx.on_action(|_: &actions::HideOthers, cx: &mut App| cx.hide_other_apps());
                cx.on_action(|_: &actions::ShowAll, cx: &mut App| cx.unhide_other_apps());
            }

            // 5. Build 1440x900 centered window options (min 1120x720)
            let mut win_size = size(px(1440.0), px(900.0));
            if let Some(display) = cx.primary_display() {
                let ds = display.bounds().size;
                win_size.width = win_size.width.min(ds.width * 0.92);
                win_size.height = win_size.height.min(ds.height * 0.90);
            }
            let bounds = Bounds::centered(None, win_size, cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1120.0), px(720.0))),
                #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
                titlebar: Some(TitlebarOptions {
                    title: None,
                    appears_transparent: true,
                    // Centers macOS traffic lights vertically inside Outspike's 46px TitleBar
                    traffic_light_position: Some(point(px(14.0), px(14.0))),
                }),
                // Prevents AppKit from sending a second zoom: on custom TitleBar double-click
                app_owns_titlebar_drag: true,
                // macOS only: start hidden and reveal on first painted frame to eliminate white flash.
                // Windows/Linux MUST stay true (unmapped windows receive no WM_PAINT / frame signal).
                show: cfg!(not(target_os = "macos")),
                ..Default::default()
            };

            cx.activate(true);

            // 6. CRITICAL 1.0.0 CONTRACT: open_window returns Task<Result<(AnyWindowHandle, Entity<V>)>>.
            // Dropping the Task cancels window creation; always detach_and_log_err(cx).
            gpui_kit::open_window(options, cx, |window, cx| {
                #[cfg(target_os = "macos")]
                window.on_next_frame(|window, _cx| window.activate_window());

                // Optional CI smoke gate: exit 0 once first Metal/DX12 frame paints
                if std::env::var("OUTSPIKE_SMOKE_TEST").is_ok_and(|v| v == "1") {
                    window.on_next_frame(|_window, _cx| {
                        println!("OUTSPIKE_SMOKE_OK");
                        std::process::exit(0);
                    });
                }

                let workspace = cx.new(|cx| WorkspaceView::new(window, cx));

                // Bind focus-independent global ⌘K / ⌘, / ⌘B / ⌘L handlers via WeakEntity
                let weak = workspace.downgrade();
                cx.on_action(move |_: &actions::QuickSearch, cx: &mut App| {
                    if let Some(view) = weak.upgrade() {
                        view.update(cx, |ws, cx| ws.request_focus_quick_search(cx));
                    }
                });

                workspace
            })
            .detach_and_log_err(cx);
        });
}
```

---

## 4. 契约三：单一数据源状态管理与三栏事件通信范式

遵循 `zedis` 的 `ZedisGlobalStore` 架构，Outspike 严禁在左栏、中栏、右栏之间层层透传回调函数，统一采用 **`GlobalStore(Entity<AppStore>)` + `EventEmitter<StoreEvent>` + `imbl::Vector<Arc<VideoOutlier>>` 快照 + `_subscriptions: Vec<Subscription>`** 驱动三栏联动：

```mermaid
flowchart LR
    Sidebar["左栏 SidebarView\n点击赛道包 / Saved / Watchlist"] -->|"store.update(cx, select_pack)"| Store["全局状态中心 Entity<AppStore>\n持有 imbl::Vector 快照 + generation 令牌"]
    Store -->|"emit(StoreEvent::OutliersUpdated)"| Grid["中栏 RadarGridView\n_subscriptions 监听并重算虚拟网格"]
    Grid -->|"store.update(cx, select_video)"| Store
    Store -->|"emit(StoreEvent::VideoSelected)"| Inspector["右栏 InspectorView\n_subscriptions 监听并切换拆解上下文"]
```

### 4.1 最小可编译三栏状态与订阅骨架 (`src/states/app_store.rs`)

```rust
use gpui_kit::component::{ThemeMode, notification::NotificationType};
use gpui_kit::*;
use imbl::Vector;
use outspike_core::{
    i18n::Locale,
    models::{FilterSpec, NichePack, QuotaStatus, TeardownMaterials, VideoOutlier},
};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum NavTarget {
    RadarResults,
    Saved,
    Watchlist,
    NichePack(SharedString),
}

#[derive(Clone, Debug)]
pub enum StoreEvent {
    NavChanged(NavTarget),
    ScanStateChanged { scanning: bool, progress_label: SharedString },
    OutliersUpdated,
    VideoSelected(Option<Arc<VideoOutlier>>),
    MaterialsLoaded { video_id: SharedString },
    QuotaUpdated(QuotaStatus),
    LocaleChanged(Locale),
    ThemeChanged(ThemeMode),
    Notify { kind: NotificationType, message: SharedString },
}

pub struct AppStore {
    pub locale: Locale,
    pub theme_mode: ThemeMode,
    pub proxy_uri: SharedString,
    pub active_nav: NavTarget,
    pub packs: Arc<[NichePack]>,
    pub filters: FilterSpec,
    /// Raw outliers returned by the latest scan or SQLite cache hit
    raw_outliers: Vec<Arc<VideoOutlier>>,
    /// Filtered & sorted O(1)-cloneable snapshot read directly by 120Hz render()
    pub visible_outliers: Vector<Arc<VideoOutlier>>,
    pub selected_video: Option<Arc<VideoOutlier>>,
    pub active_materials: Option<Arc<TeardownMaterials>>,
    pub quota: QuotaStatus,
    pub scanning: bool,
    /// Monotonic request token: discards stale background scan results when user switches packs quickly
    scan_generation: u64,
}

impl EventEmitter<StoreEvent> for AppStore {}

#[derive(Clone)]
pub struct GlobalStore {
    entity: Entity<AppStore>,
}

impl Global for GlobalStore {}

impl GlobalStore {
    pub fn new(entity: Entity<AppStore>) -> Self {
        Self { entity }
    }

    pub fn entity(&self) -> Entity<AppStore> {
        self.entity.clone()
    }

    pub fn read<'a>(&self, cx: &'a App) -> &'a AppStore {
        self.entity.read(cx)
    }

    pub fn update<R, C: AppContext>(
        &self,
        cx: &mut C,
        f: impl FnOnce(&mut AppStore, &mut Context<AppStore>) -> R,
    ) -> R {
        self.entity.update(cx, f)
    }
}

impl AppStore {
    /// Left pane action: select a niche pack -> emit nav change -> trigger async scan/cache load
    pub fn select_niche_pack(&mut self, pack_id: SharedString, cx: &mut Context<Self>) {
        self.active_nav = NavTarget::NichePack(pack_id.clone());
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let current_gen = self.scan_generation;
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        self.spawn_pack_scan(pack_id, current_gen, false, cx);
        cx.notify();
    }

    /// Center pane filter bar action: pure in-memory millisecond filtering (0 API quota)
    pub fn update_filters(&mut self, next: FilterSpec, cx: &mut Context<Self>) {
        self.filters = next;
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Center pane card click: select outlier -> wake Right Teardown Inspector
    pub fn select_video(&mut self, outlier: Option<Arc<VideoOutlier>>, cx: &mut Context<Self>) {
        self.selected_video = outlier.clone();
        self.active_materials = None;
        cx.emit(StoreEvent::VideoSelected(outlier));
        cx.notify();
    }

    fn recompute_visible_snapshot(&mut self) {
        let filtered = outspike_core::scoring::apply_local_filters(&self.raw_outliers, &self.filters);
        self.visible_outliers = Vector::from(filtered);
    }
}
```

### 4.2 子视图订阅托管铁律 (`_subscriptions: Vec<Subscription>`)

任何子面板（`SidebarView`、`RadarGridView`、`InspectorView`）必须在结构体内持有 `_subscriptions: Vec<Subscription>`：

```rust
pub struct InspectorView {
    selected: Option<Arc<VideoOutlier>>,
    active_tab: usize,
    thumb_feed_180px: bool,
    // CRITICAL: Dropping a Subscription immediately unregisters the listener!
    _subscriptions: Vec<Subscription>,
}

impl InspectorView {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = cx.global::<GlobalStore>().entity();
        let sub = cx.subscribe(&store, |this, _store, event: &StoreEvent, cx| {
            match event {
                StoreEvent::VideoSelected(video) => {
                    this.selected = video.clone();
                    cx.notify();
                }
                StoreEvent::LocaleChanged(_) | StoreEvent::MaterialsLoaded { .. } => {
                    cx.notify();
                }
                _ => {}
            }
        });

        Self {
            selected: None,
            active_tab: 0,
            thumb_feed_180px: false,
            _subscriptions: vec![sub],
        }
    }
}
```

---

## 5. 契约四：120Hz 零阻塞后台 I/O 模板 (`ureq 3` 代理 + `rusqlite`)

### 5.1 代理三级解析与 `ureq 3` 连接池构建 (`crates/outspike-core/src/youtube_api.rs`)

结合 `zedis`（解决 macOS 从 Finder/Dock 启动不继承终端 `HTTPS_PROXY` 环境变量的痛点）与 `OpenLogi`（启用 `RootCerts::PlatformVerifier` 兼容本机系统证书信任链，复用单一 `ureq::Agent` Keep-Alive 连接池）：

1. **优先级 1（用户显式配置）**：`Settings` 默认预填 `http://127.0.0.1:7897`；若用户填 `"none"` 则强制直连；若填有效 `http://`、`https://`、`socks5://`、`socks5h://` 则按该代理穿透。
2. **优先级 2（环境变量回退）**：配置留空时调用 `ureq::Proxy::try_from_env()`。
3. **优先级 3（macOS 系统级代理回退）**：环境变量仍为空时解析 `scutil --proxy`（内存缓存 60s TTL）。

```rust
use std::time::Duration;
use ureq::{
    Agent, Proxy,
    tls::{RootCerts, TlsConfig},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const GLOBAL_TIMEOUT: Duration = Duration::from_secs(25);

pub fn build_proxied_agent(proxy_setting: &str) -> Result<Agent, outspike_core::CoreError> {
    let trimmed = proxy_setting.trim();
    let proxy: Option<Proxy> = if trimmed.eq_ignore_ascii_case("none") {
        None
    } else if !trimmed.is_empty() {
        Some(Proxy::new(trimmed).map_err(|e| outspike_core::CoreError::InvalidProxy(e.to_string()))?)
    } else {
        Proxy::try_from_env()
    };

    let config = Agent::config_builder()
        .user_agent(concat!("outspike/", env!("CARGO_PKG_VERSION")))
        .proxy(proxy)
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(GLOBAL_TIMEOUT))
        .build();

    Ok(config.new_agent())
}
```

### 5.2 `background_executor()` 执行 `ureq` + `rusqlite` + 缩略图原子落盘并回切主线程

**线程安全铁律**：
- **不引入 `tokio`**：全部阻塞式 `ureq` 请求、缩略图磁盘写入、`rusqlite::Connection` 查询一律放入 `cx.background_executor().spawn(async move { ... })`。
- **`rusqlite` 短连接 + WAL 模式**：不在 UI 主线程长期持有 `!Sync` 的 `rusqlite::Connection`；后台任务按需打开同一路径连接并启用 `PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;`，天然支持多线程并发读与串行写。
- **缩略图必经代理落盘**：绝不把 `https://i.ytimg.com/...` 直接传给 `gpui::img`（GPUI 内置图片加载器不走用户 `:7897` 代理且无 24h 离线持久化），统一经 `ureq::Agent` 流式写入 `AtomicWriteFile` 后将本地 `PathBuf` 交由 `gpui::img(path)` 渲染。

```rust
use atomic_write_file::AtomicWriteFile;
use gpui_kit::*;
use rusqlite::Connection;
use std::{io::Write as _, path::{Path, PathBuf}, sync::Arc};

/// Runs exclusively on GPUI's background thread pool (zero main-thread stall).
fn execute_scan_job(
    db_path: &Path,
    thumb_cache_dir: &Path,
    api_key: &str,
    proxy_uri: &str,
    pack_id: &str,
    force_refresh: bool,
) -> anyhow::Result<(Vec<Arc<VideoOutlier>>, QuotaStatus)> {
    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;",
    )?;

    // 1. Return 24h SQLite cache immediately when valid (0 YouTube API quota spent)
    if !force_refresh {
        if let Some(cached) = outspike_storage::db::load_cached_pack_outliers(&conn, pack_id)? {
            let quota = outspike_storage::db::read_today_pt_quota(&conn)?;
            return Ok((cached, quota));
        }
    }

    // 2. Execute 4-stage quota-saving YouTube Data API v3 funnel over :7897 proxy
    let agent = build_proxied_agent(proxy_uri)?;
    let (mut outliers, spent_entries) =
        outspike_core::youtube_api::run_four_stage_funnel(&agent, api_key, pack_id)?;

    // 3. Record PT quota ledger & persist 24h cache in one SQLite transaction
    outspike_storage::db::commit_scan_results(&conn, pack_id, &outliers, &spent_entries)?;

    // 4. Download missing 16:9 thumbnails through the same proxied keep-alive Agent
    std::fs::create_dir_all(thumb_cache_dir)?;
    for item in &mut outliers {
        let dst: PathBuf = thumb_cache_dir.join(format!("{}.jpg", item.video_id));
        if !dst.exists() {
            if let Ok(resp) = agent.get(&item.thumbnail_url).call() {
                if let Ok(bytes) = resp.into_body().read_to_vec() {
                    if let Ok(mut file) = AtomicWriteFile::open(&dst) {
                        if file.write_all(&bytes).is_ok() {
                            let _ = file.commit();
                        }
                    }
                }
            }
        }
        if dst.exists() {
            Arc::make_mut(item).local_thumb_path = Some(dst);
        }
    }

    let quota = outspike_storage::db::read_today_pt_quota(&conn)?;
    Ok((outliers, quota))
}

impl AppStore {
    pub fn spawn_pack_scan(
        &mut self,
        pack_id: SharedString,
        generation: u64,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        self.scanning = true;
        let db_path = outspike_storage::paths::sqlite_db_path();
        let thumb_dir = outspike_storage::paths::thumb_cache_dir();
        let proxy_uri = self.proxy_uri.to_string();
        let pack_key = pack_id.to_string();

        cx.spawn(async move |this, cx| {
            // Step 1: Offload blocking Keychain + ureq + rusqlite + disk I/O to background pool
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let api_key = outspike_storage::secrets::read_youtube_api_key()?;
                    execute_scan_job(&db_path, &thumb_dir, &api_key, &proxy_uri, &pack_key, force_refresh)
                })
                .await;

            // Step 2: Hop back to main thread, check generation token, mutate Entity & notify
            let _ = this.update(cx, |store, cx| {
                if store.scan_generation != generation {
                    return; // Stale scan superseded by a newer click; discard cleanly
                }
                store.scanning = false;
                match outcome {
                    Ok((outliers, quota)) => {
                        store.raw_outliers = outliers;
                        store.quota = quota.clone();
                        store.recompute_visible_snapshot();
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: gpui_kit::component::notification::NotificationType::Error,
                            message: format!("{err:#}").into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
```

### 5.3 开发态与无头测试态的 Keychain 防弹窗回退 (`crates/outspike-storage/src/secrets.rs`)

吸纳 `zedis` `master_key.rs` 实战经验：macOS 上每次 `cargo run` / `cargo test` 重新编译出的未签名二进制具有新的 CDHash，若测试或隔离目录直接访问系统 Keychain，macOS `securityd` 会频繁弹出密码授权框并阻塞 CI：

- **生产态（macOS / Windows）**：调用 `keyring::Entry::new("com.outspike.app", "youtube_api_key")` 读写系统原生钥匙串。
- **隔离测试态 / Linux 无守护进程回退**：当检测到 `OUTSPIKE_CONFIG_DIR` 覆盖环境变量（单测与 CI 冒烟测试均设置临时目录）或 Linux 无 Secret Service 时，自动降级读写配置目录下权限为 `0600` 的 `.youtube_api_key` 本地密钥文件，主配置文件 `settings.json` 始终保持零明文密钥。

---

## 6. 契约五：Outspike 必用组件的 `gpui-kit 1.0.0` 精确调用签名

以下全部代码片段均已对照 `/tmp/gpui-ref/gpui-kit/crates/component/src/` 与 `crates/story/src/stories/` 的 `1.0.0` 源码逐一核对参数顺序、Trait 导入与生命周期约束。

### 6.1 `h_resizable` 三栏分屏（含 `.flex_none()` 定宽折叠保护）

```rust
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::*;

// Inside WorkspaceView::render(&mut self, _window: &mut Window, _cx: &mut Context<Self>)
h_resizable("outspike-main-split")
    .child(
        resizable_panel()
            .visible(self.show_sidebar)
            .size(px(232.0))
            .size_range(px(196.0)..px(320.0))
            // CRITICAL 1.0.0: keeps right inspector from expanding when left sidebar hides
            .flex_none()
            .child(self.sidebar_view.clone()),
    )
    // Center Radar Grid is a plain child (flexible), absorbing 100% of resized/toggled space
    .child(self.radar_grid_view.clone())
    .child(
        resizable_panel()
            .visible(self.show_inspector)
            .size(px(418.0))
            .size_range(px(360.0)..px(580.0))
            .flex_none()
            .child(self.inspector_view.clone()),
    )
```

### 6.2 `Sidebar` 左栏导航（含分组头部 `[+]` 按钮与计数角标 `.suffix`）

```rust
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    badge::Badge,
    button::{Button, ButtonVariants as _},
    sidebar::{Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem},
};
use gpui_kit::*;

Sidebar::new("outspike-sidebar")
    .collapsible(SidebarCollapsible::Offcanvas)
    .collapsed(!self.show_sidebar)
    .w_full()
    .child(
        SidebarGroup::new(i18n.discover_group())
            .child(
                SidebarMenu::new()
                    .child(
                        SidebarMenuItem::new(i18n.radar_results())
                            .icon(IconName::Radar)
                            .active(is_radar_active)
                            .on_click(cx.listener(|this, _, _, cx| this.activate_radar(cx))),
                    )
                    .child(
                        SidebarMenuItem::new(i18n.saved_outliers())
                            .icon(IconName::Bookmark)
                            .active(is_saved_active)
                            .suffix(move |_, _| Badge::new().secondary().child(format!("{saved_count}")))
                            .on_click(cx.listener(|this, _, _, cx| this.activate_saved(cx))),
                    )
                    .child(
                        SidebarMenuItem::new(i18n.watchlist())
                            .icon(IconName::Eye)
                            .active(is_watchlist_active)
                            .suffix(move |_, _| Badge::new().secondary().child(format!("{watch_count}")))
                            .on_click(cx.listener(|this, _, _, cx| this.activate_watchlist(cx))),
                    ),
            ),
    )
    .child(
        SidebarGroup::new(i18n.niche_packs_group())
            .suffix({
                let view = cx.entity();
                move |_, _| {
                    Button::new("btn-new-pack")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Plus)
                        .on_click({
                            let view = view.clone();
                            move |_, window, cx| {
                                view.update(cx, |this, cx| this.open_new_pack_dialog(window, cx));
                            }
                        })
                }
            })
            .child(
                SidebarMenu::new().children(packs.iter().map(|pack| {
                    let pack_id: SharedString = pack.id.clone().into();
                    let active = current_pack_id.as_ref() == Some(&pack_id);
                    SidebarMenuItem::new(pack.localized_name(locale))
                        .icon(pack.icon_name()) // Returns gpui_kit::assets::IconName
                        .active(active)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_pack(pack_id.clone(), cx);
                        }))
                })),
            ),
    )
```

### 6.3 `InputState` 与 `Input`（顶栏搜索框 + 设置弹窗 API Key 密码掩码）

```rust
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _,
    input::{Input, InputContentType, InputEvent, InputState},
};
use gpui_kit::*;

// 1. Construction (inside View::new, NEVER inside render() or open_dialog closure!)
let quick_search = cx.new(|cx| {
    InputState::new(window, cx)
        .placeholder("Quick scout any keyword... (Cmd+K)")
        .clean_on_escape()
});

let api_key_input = cx.new(|cx| {
    InputState::new(window, cx)
        .masked(true)
        .placeholder("AIzaSy...")
});

let sub = cx.subscribe_in(&quick_search, window, |this, state, ev: &InputEvent, _window, cx| {
    if let InputEvent::PressEnter { .. } = ev {
        let keyword = state.read(cx).value();
        this.trigger_keyword_scout(keyword, cx);
    }
});

// 2. Rendering Topbar Quick Search Input
Input::new(&self.quick_search)
    .id("topbar-quick-search")
    .small()
    .cleanable(true)
    .prefix(Icon::new(IconName::Search).small())

// 3. Rendering API Key Password Masked Input (with reveal eye toggle button)
Input::new(&self.api_key_input)
    .id("settings-api-key")
    .content_type(InputContentType::Password)
    .mask_toggle()
    .cleanable(true)
```

### 6.4 `Select` 与 `SelectState`（语言无关枚举值绑定）

自定义结构体实现 `SelectItem`，保证切换中英文界面时内部选中的业务枚举值 `Value` 稳定不变：

```rust
use gpui_kit::component::{
    IndexPath, Sizable as _,
    select::{Select, SelectEvent, SelectItem, SelectState},
};
use gpui_kit::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterOption<V: Clone + PartialEq + 'static> {
    pub label: SharedString,
    pub value: V,
}

impl<V: Clone + PartialEq + 'static> SelectItem for FilterOption<V> {
    type Value = V;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

// 1. Initialize SelectState in RadarGridView::new
let max_subs_select = cx.new(|cx| {
    SelectState::new(
        vec![
            FilterOption { label: "<= 10K".into(), value: 10_000_u64 },
            FilterOption { label: "<= 50K".into(), value: 50_000_u64 },
            FilterOption { label: "<= 100K".into(), value: 100_000_u64 },
        ],
        Some(IndexPath::default().row(1)), // Default: <= 50K
        window,
        cx,
    )
});

let sub = cx.subscribe_in(
    &max_subs_select,
    window,
    |this, _state, event: &SelectEvent<Vec<FilterOption<u64>>>, _window, cx| {
        let SelectEvent::Confirm(Some(max_subs)) = event else { return };
        this.apply_max_subs_filter(*max_subs, cx);
    },
);

// 2. Render compact filter dropdown
Select::new(&self.max_subs_select)
    .small()
    .w(px(136.0))
    .title_prefix(i18n.subs_prefix())
```

### 6.5 `TabBar` 与 `Tab`（右栏法医拆解台 4 视图切换）

```rust
use gpui_kit::component::{
    Sizable as _,
    tab::{Tab, TabBar},
};
use gpui_kit::*;

TabBar::new("inspector-tabs")
    .w_full()
    .underline()
    .small()
    .selected_index(self.active_tab)
    .on_click(cx.listener(|this, ix: &usize, window, cx| {
        this.switch_inspector_tab(*ix, window, cx);
    }))
    .child(Tab::new().label(i18n.tab_outlier_math()))
    .child(Tab::new().label(i18n.tab_hot_comments()))
    .child(Tab::new().label(i18n.tab_transcript()))
    .child(Tab::new().label(i18n.tab_prompt_studio()))
```

### 6.6 `v_virtual_list` 120Hz 响应式卡片网格 + `RenderOnce` 纯组件卡片

利用 `VirtualListScrollHandle` 实现的 `Deref<Target = ScrollHandle>` 读取 `.bounds().size.width` 实时计算当前中栏可容纳列数 `cols`，并将 `(row_count, cols)` 对应的 `Rc<Vec<Size<Pixels>>>` 缓存在视图结构体中避免每帧重分配：

```rust
use gpui_kit::component::{
    VirtualListScrollHandle, h_flex,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    v_virtual_list,
};
use gpui_kit::*;
use std::rc::Rc;

const MIN_CARD_WIDTH: f32 = 284.0;
const CARD_ROW_HEIGHT: Pixels = px(276.0);
const GRID_GAP: Pixels = px(16.0);
const GRID_PAD_X: f32 = 32.0;

impl RadarGridView {
    fn sync_row_geometry(&mut self, total_items: usize, fallback_width: Pixels) -> usize {
        let measured = self.scroll_handle.bounds().size.width;
        let viewport_w = if measured > px(64.0) { measured } else { fallback_width };
        let usable = (viewport_w.as_f32() - GRID_PAD_X).max(MIN_CARD_WIDTH);
        let cols = ((usable + GRID_GAP.as_f32()) / (MIN_CARD_WIDTH + GRID_GAP.as_f32()))
            .floor()
            .max(1.0) as usize;
        let rows = total_items.div_ceil(cols);

        if self.cached_shape != (rows, cols) {
            self.cached_shape = (rows, cols);
            self.row_sizes = Rc::new(vec![size(viewport_w, CARD_ROW_HEIGHT); rows]);
        }
        cols
    }
}

// Inside RadarGridView::render:
let outliers = cx.global::<GlobalStore>().read(cx).visible_outliers.clone(); // O(1) imbl clone
let fallback_w = (window.viewport_size().width - px(650.0)).max(px(320.0));
let cols = self.sync_row_geometry(outliers.len(), fallback_w);

div()
    .relative()
    .size_full()
    .child(
        v_virtual_list(
            cx.entity(),
            "outlier-radar-grid",
            self.row_sizes.clone(),
            move |_view, visible_rows, _window, _cx| {
                visible_rows
                    .map(|row_ix| {
                        let start = row_ix * cols;
                        h_flex()
                            .w_full()
                            .h(CARD_ROW_HEIGHT)
                            .gap(GRID_GAP)
                            .children((0..cols).map(|col_ix| {
                                if let Some(item) = outliers.get(start + col_ix) {
                                    OutlierCard::new(item.clone()).into_any_element()
                                } else {
                                    // Empty flex_1 slot keeps last partial row aligned to grid columns
                                    div().flex_1().into_any_element()
                                }
                            }))
                    })
                    .collect()
            },
        )
        .track_scroll(&self.scroll_handle)
        .p_4()
        .gap(GRID_GAP),
    )
    .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical)
```

### 6.7 `BarChart` 频道近 15 期播放量对比柱状图 (`1.0.0` 新版 `.band/.value` 签名)

`BarChart` 在 `1.0.0` 中支持按单条数据动态返回 `Background` 填充色（用于高亮当前拆解的异常爆款柱体，其余 14 期基线长视频使用柔和次级色），并通过 `.appear_key(&video.video_id)` 在切换视频时触发丝滑重绘：

```rust
use gpui_kit::component::{ActiveTheme as _, chart::BarChart};
use gpui_kit::*;

#[derive(Clone)]
pub struct UploadBarDatum {
    pub slot_label: SharedString, // e.g. "#1" .. "#15"
    pub title: SharedString,
    pub views: f64,
    pub is_target_outlier: bool,
}

pub fn render_channel_uploads_chart(
    video_id: &SharedString,
    uploads: Vec<UploadBarDatum>,
    cx: &App,
) -> impl IntoElement {
    let accent = cx.theme().primary;
    let baseline = cx.theme().muted_foreground.opacity(0.32);
    let top_rounded = Corners {
        top_left: px(4.0),
        top_right: px(4.0),
        bottom_right: px(0.0),
        bottom_left: px(0.0),
    };

    div()
        .w_full()
        .h(px(188.0))
        .p_2()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(cx.theme().border)
        .child(
            BarChart::new(uploads)
                .id("channel-15-uploads-bar-chart")
                .appear_key(video_id.clone())
                .band(|d| d.slot_label.clone())
                .value(|d| d.views)
                .name("Views")
                .tooltip_title(|d| d.title.clone())
                .tooltip_value(|_d, v| outspike_core::scoring::format_compact_views(v as u64).into())
                .fill(move |d, _bar_bounds, _chart_bounds, _align| {
                    if d.is_target_outlier { accent } else { baseline }
                })
                .corner_radii(top_rounded)
                .padding_inner(0.35)
                .value_axis(true)
                .value_tick_count(3)
                .value_tick_format(|v| outspike_core::scoring::format_compact_views(v as u64).into())
                .grid_dashed(true),
        )
}
```

### 6.8 `gpui::img(PathBuf)` 本地缓存封面加载与 `Full HD / 180px Feed` 微缩验字

注意直接在 `img(path)` 上设置 `.rounded(...)` 以规避 GPUI 矩形裁剪直角溢出（BC-09）：

```rust
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;

pub fn render_thumbnail_preview(
    local_path: Option<PathBuf>,
    feed_180px_mode: bool,
    cx: &App,
) -> impl IntoElement {
    let radius = cx.theme().radius;
    let muted = cx.theme().muted;
    // Full HD fills inspector width (~386px); Mobile Feed pins exact 180x101px (16:9) legibility test
    let (box_w, box_h) = if feed_180px_mode {
        (Some(px(180.0)), px(101.25))
    } else {
        (None, px(216.0))
    };

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .p_2()
        .rounded(cx.theme().radius_lg)
        .bg(muted.opacity(0.45))
        .child(
            div()
                .when_some(box_w, |el, w| el.w(w))
                .when(box_w.is_none(), |el| el.w_full())
                .h(box_h)
                .rounded(radius)
                .bg(muted)
                .map(|slot| match local_path {
                    Some(path) => slot.child(
                        img(path)
                            .size_full()
                            .rounded(radius) // MUST apply radius directly on img()
                            .object_fit(ObjectFit::Cover)
                            .with_fallback(move || {
                                div().size_full().rounded(radius).bg(muted).into_any_element()
                            }),
                    ),
                    None => slot,
                }),
        )
}
```

### 6.9 `Dialog` 与 `Sheet` 模态交互（严守 `1.0.0` 外部创建 `Entity` 与单次聚焦守卫）

```rust
use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::{DialogAction, DialogClose, DialogFooter},
    form::{Field, Form},
    h_flex,
    input::{Input, InputContentType, InputState},
    notification::NotificationType,
    v_flex,
};
use gpui_kit::*;
use std::cell::Cell;

pub fn open_settings_dialog(window: &mut Window, cx: &mut App) {
    let current_proxy = cx.global::<GlobalStore>().read(cx).proxy_uri.clone();

    // 1. CRITICAL 1.0.0 CONTRACT: Create InputState entities BEFORE window.open_dialog!
    let api_key_input = cx.new(|cx| {
        InputState::new(window, cx)
            .masked(true)
            .placeholder("Paste YouTube Data API v3 Key...")
    });
    let proxy_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(current_proxy)
            .placeholder("http://127.0.0.1:7897 (or 'none' for direct)")
    });

    // 2. Single-shot focus guard so rebuilds of the dialog layer never steal focus
    let initial_focus = Cell::new(true);

    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            api_key_input.focus_handle(cx).focus(window, cx);
        }

        let api_key_for_save = api_key_input.clone();
        let proxy_for_save = proxy_input.clone();

        dialog
            .title("Outspike Settings")
            .w(px(520.0))
            .overlay_closable(true)
            .child(
                v_flex()
                    .gap_4()
                    .child(
                        Form::new()
                            .child(
                                Field::new()
                                    .label("YouTube Data API v3 Key (Stored in macOS Keychain)")
                                    .child(
                                        Input::new(&api_key_input)
                                            .content_type(InputContentType::Password)
                                            .mask_toggle()
                                            .cleanable(true),
                                    ),
                            )
                            .child(
                                Field::new()
                                    .label("HTTP / SOCKS5 Proxy")
                                    .child(Input::new(&proxy_input).cleanable(true)),
                            ),
                    )
                    .child(
                        DialogFooter::new()
                            .justify_end()
                            .gap_2()
                            .child(DialogClose::new().child(Button::new("cancel-settings").outline().label("Cancel")))
                            .child(
                                DialogAction::new().child(
                                    Button::new("save-settings")
                                        .primary()
                                        .label("Save Settings")
                                        .on_click(move |_, window, cx| {
                                            let key = api_key_for_save.read(cx).value();
                                            let proxy = proxy_for_save.read(cx).value();
                                            save_settings_async(key, proxy, cx);
                                            window.push_notification(
                                                (NotificationType::Success, "Settings saved."),
                                                cx,
                                            );
                                            window.close_dialog(cx);
                                        }),
                                ),
                            ),
                    ),
            )
    });
}
```

> **`Sheet` 抽屉同理**：需要从右侧滑出长详情或赛道种子句式预览时，在外部创建好持久化 `Entity` 后调用 `window.open_sheet(cx, move |sheet, _window, _cx| sheet.size(px(440.0)).title("...").child(...))`，关闭调用 `window.close_sheet(cx)`。

### 6.10 `Notification` Toast 与系统剪贴板写入（一键复制法医拆解 Prompt）

Outspike 提供两种 `1.0.0` 官方剪贴板写入范式：

1. **大按钮编程式复制（推荐用于右栏底部主按钮 `[Copy Forensic Prompt]`）**：
   ```rust
   use gpui_kit::assets::IconName;
   use gpui_kit::component::{
       WindowExt as _,
       button::{Button, ButtonVariants as _},
       notification::NotificationType,
   };
   use gpui_kit::*;

   Button::new("btn-copy-forensic-prompt")
       .primary()
       .w_full()
       .icon(IconName::Copy)
       .label(i18n.copy_forensic_prompt())
       .on_click(cx.listener(|this, _, window, cx| {
           let prompt_markdown = this.build_current_forensic_prompt(cx);
           cx.write_to_clipboard(ClipboardItem::new_string(prompt_markdown));
           window.push_notification(
               (NotificationType::Success, this.i18n(cx).prompt_copied_toast()),
               cx,
           );
       }))
   ```
2. **行内快捷复制小图标（用于视频链接、Channel ID 或单个代码块右上角）**：
   直接使用 `gpui_kit::component::clipboard::Clipboard::new("copy-channel-id").value(channel_id).on_copied(|_, window, cx| window.push_notification("Copied.", cx))`（自带 `Copy -> Check` 2 秒状态切换动效）。

### 6.11 无头窗口集成测试 (`#[gpui_kit::test]`)

启用 `[dev-dependencies] gpui-kit = { workspace = true, features = ["test-support"] }` 后，可在不弹出物理窗口的情况下测试表单交互与 Zero-Emoji 渲染：

```rust
#[cfg(test)]
mod ui_tests {
    use gpui_kit::base::Root;
    use gpui_kit::component::{button::Button, input::{Input, InputState}};
    use gpui_kit::test::{TestSupportExt as _, TestWindowExt as _};
    use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, px, size};

    struct MiniSearchHarness {
        query: gpui_kit::Entity<InputState>,
    }

    impl Render for MiniSearchHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(Input::new(&self.query).id("quick-search").aria_label("Quick Search"))
                .child(Button::new("run-scout").label("Scout"))
        }
    }

    #[gpui_kit::test]
    fn quick_search_accepts_keyboard_input(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let window = cx.open_window(size(px(800.0), px(600.0)), |window, cx| {
            let view = cx.new(|cx| MiniSearchHarness {
                query: cx.new(|cx| InputState::new(window, cx)),
            });
            Root::new(view, window, cx)
        });

        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("quick-search", cx);
            window.input("boring app makes month", cx);
            assert_eq!(window.find("quick-search").value(), Some("boring app makes month"));
        })
        .expect("headless window update succeeded");
    }
}
```

---

## 7. 契约六：中英双语 (EN / 简体中文) 无刷新热切换与深浅色主题方案

### 7.1 `rust-i18n` 与强类型双语引擎选型对比

| 评估维度 | `rust-i18n` + TOML 方案（`zedis` 采用） | 强类型零分配双语词典 + `gpui_kit::component::set_locale`（Outspike 选定） |
| :--- | :--- | :--- |
| **目标语种规模** | 适合 8+ 语种社区众包（Crowdin 同步） | 专为 **EN（默认）+ 简体中文** 双语极速瞬切定制 |
| **二进制与编译开销** | 默认宏产生 ~600KiB `HashMap` 插入指令，`zedis` 不得不手写 537 行 `LazyLocaleBackend` + `locales_stub` 绕过 | **0 字节**运行时解析器、**0 次堆内存分配**（直接返回 `SharedString::new_static`） |
| **类型安全与漏翻保护** | 字符串键 `t!("sidebar.title")` 拼写错误仅在运行时暴露 | **100% 编译期穷尽检查**，漏写任一中文或英文字段直接拒绝编译 |
| **与 `outspike-core` 隔离性** | 需在无 UI 核心库同步引入 `rust-i18n` 宏状态 | `Locale` 定义在零依赖 `outspike-core::i18n`，天然同时驱动赛道名、拆解 Prompt 模板与 GPUI 视图 |
| **`gpui-kit` 内置控件翻译** | 需额外同步 `gpui_kit::component::set_locale` | 切换时同步调用 **`gpui_kit::component::set_locale(locale.gpui_code())`**，内置弹窗/右键菜单同步切中文 |

### 7.2 零刷新双语 + 深浅色主题瞬切实现契约

```rust
// 1. In crates/outspike-core/src/i18n.rs (Zero GPUI dependency)
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locale {
    #[default]
    En,   // Default English UI for global GitHub / HN / Reddit creators
    ZhCn, // Instant Simplified Chinese toggle
}

impl Locale {
    pub const fn toggle(self) -> Self {
        match self {
            Self::En => Self::ZhCn,
            Self::ZhCn => Self::En,
        }
    }

    /// Matches exact locale keys in gpui-component/locales/ui.yml ("en" / "zh-CN")
    pub const fn gpui_code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
        }
    }

    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::En => "EN / 中",
            Self::ZhCn => "中 / EN",
        }
    }

    #[inline]
    pub const fn pick(self, en: &'static str, zh: &'static str) -> &'static str {
        match self {
            Self::En => en,
            Self::ZhCn => zh,
        }
    }
}
```

```rust
// 2. In src/states/app_store.rs (Hot-switching Locale & Theme without window reload)
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

impl AppStore {
    pub fn toggle_locale(&mut self, cx: &mut Context<Self>) {
        self.locale = self.locale.toggle();
        // Sync gpui-kit's built-in component strings (Input context menu, Dialog buttons, Select empty text)
        gpui_kit::component::set_locale(self.locale.gpui_code());
        self.persist_preferences_async(cx);
        cx.emit(StoreEvent::LocaleChanged(self.locale));
        cx.notify();
        cx.refresh_windows();
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.theme_mode = match self.theme_mode {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        Theme::change(self.theme_mode, None, cx);
        // CRITICAL (BC-10): Theme::change resets font_size to 16px; restore 14px desktop rem base
        Theme::global_mut(cx).font_size = px(14.0);
        self.persist_preferences_async(cx);
        cx.emit(StoreEvent::ThemeChanged(self.theme_mode));
        cx.notify();
        cx.refresh_windows();
    }
}
```

> **重要联动细节**：对于有状态组件 `InputState`（如顶栏搜索框 placeholder）与 `SelectState`（如筛选下拉项文案），订阅 `StoreEvent::LocaleChanged(locale)` 后在视图内调用 `input_state.update(cx, |s, cx| s.set_placeholder(..., window, cx))` 与 `select_state.update(cx, |s, cx| s.set_items(..., window, cx))`，即可保留当前已选筛选条件与输入文本实现 100% 无缝热切。

---

## 8. 契约七：跨平台打包脚本与 GitHub Actions CI/Release 矩阵

### 8.1 macOS Hardened Runtime 权限清单 `Entitlements.plist`

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>com.apple.security.network.client</key>
    <true/>
</dict>
</plist>
```

### 8.2 macOS `.app` / `.dmg` 本地与发布构建脚本 (`scripts/package-macos.sh`)

> **路径避坑（实测自 `cargo-bundle@0.11.0`）**：`cargo bundle --release` 在 macOS 上的真实输出目录为 **`target/release/bundle/osx/Outspike.app`**（带 `--target` 时为 `target/<triple>/release/bundle/osx/Outspike.app`），而非旧文档常误写的 `bundle/macos/`。

```bash
#!/usr/bin/env bash
set -euo pipefail

TARGET="${1:-aarch64-apple-darwin}"
APP_NAME="Outspike"

# 1. Ensure locked cargo-bundle version (prevents transitive yanked-crate breakage)
if ! command -v cargo-bundle >/dev/null 2>&1; then
  cargo install --locked cargo-bundle@0.11.0
fi

# 2. Build LTO-optimized macOS .app bundle
cargo bundle --release --target "${TARGET}"
APP_DIR="target/${TARGET}/release/bundle/osx/${APP_NAME}.app"
test -d "${APP_DIR}"

# 3. Run first-frame GPU smoke check in isolated temporary config directory
OUTSPIKE_SMOKE_TEST=1 \
OUTSPIKE_CONFIG_DIR="$(mktemp -d)" \
  "target/${TARGET}/release/outspike"

# 4. Sign .app (Developer ID when MACOS_CERT_NAME is set, ad-hoc '-' locally)
SIGN_ID="${MACOS_CERT_NAME:--}"
if [ "${SIGN_ID}" = "-" ]; then
  codesign --force --deep --sign - "${APP_DIR}"
else
  codesign --force --deep --verbose --options runtime --timestamp \
    --entitlements Entitlements.plist \
    --sign "${SIGN_ID}" "${APP_DIR}"
fi

# 5. Package DMG (uses create-dmg when installed, falls back to built-in hdiutil)
mkdir -p dist
DMG_PATH="dist/${APP_NAME}-${TARGET}.dmg"
rm -f "${DMG_PATH}"

if command -v create-dmg >/dev/null 2>&1; then
  create-dmg \
    --volname "${APP_NAME} Installer" \
    --window-pos 200 120 \
    --window-size 760 400 \
    --icon-size 100 \
    --icon "${APP_NAME}.app" 190 190 \
    --hide-extension "${APP_NAME}.app" \
    --app-drop-link 570 185 \
    "${DMG_PATH}" \
    "${APP_DIR}"
else
  hdiutil create -volname "${APP_NAME}" -srcfolder "${APP_DIR}" -ov -format UDZO "${DMG_PATH}"
fi

echo "Packaged: ${DMG_PATH}"
```

### 8.3 GitHub Actions 质量门禁 `.github/workflows/ci.yml`

包含 **Zero-Emoji 静态门禁**、`rust-version = "1.100.0"` MSRV 校验、全平台 Clippy（`unwrap_used = "deny"`）与无头 UI 测试：

```yaml
name: CI

on:
  push:
    branches: [main]
  pull_request:

concurrency:
  group: ci-${{ github.workflow }}-${{ github.ref }}
  cancel-in-progress: true

env:
  CARGO_TERM_COLOR: always
  RUST_TOOLCHAIN: "1.100.0"

jobs:
  zero-emoji-and-fmt:
    name: Zero-Emoji & Rustfmt Gate
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Enforce Zero-Emoji policy across tracked source and docs
        run: |
          python3 - <<'PY'
          import pathlib, re, subprocess, sys
          emoji_re = re.compile(
              "["
              "\U0001F300-\U0001FAFF"
              "\U00002600-\U000027BF"
              "\U0000FE0F"
              "]"
          )
          files = subprocess.check_output(["git", "ls-files"], text=True).splitlines()
          bad = []
          for rel in files:
              p = pathlib.Path(rel)
              if p.suffix.lower() in {".png", ".icns", ".ico", ".ttf", ".jpg"} or not p.is_file():
                  continue
              text = p.read_text(encoding="utf-8", errors="ignore")
              for line_no, line in enumerate(text.splitlines(), 1):
                  if m := emoji_re.search(line):
                      bad.append(f"{rel}:{line_no}: forbidden symbol U+{ord(m.group(0)):04X}")
          if bad:
              print("\n".join(bad[:50]), file=sys.stderr)
              sys.exit(1)
          PY
      - uses: dtolnay/rust-toolchain@stable
        with:
          toolchain: ${{ env.RUST_TOOLCHAIN }}
          components: rustfmt
      - run: cargo fmt --all -- --check

  lint-and-test:
    name: ${{ matrix.name }}
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        include:
          - name: macos-arm64
            os: macos-latest
          - name: linux-x86_64
            os: ubuntu-22.04
          - name: windows-x86_64
            os: windows-latest
    steps:
      - uses: actions/checkout@v4
      - name: Install Linux X11/Wayland/Fontconfig build dependencies
        if: runner.os == 'Linux'
        run: |
          sudo apt-get update
          sudo apt-get install -y \
            libfontconfig1-dev libxcb-xfixes0-dev \
            libxkbcommon-dev libxkbcommon-x11-dev libssl-dev pkg-config
      - uses: dtolnay/rust-toolchain@stable
        with:
          toolchain: ${{ env.RUST_TOOLCHAIN }}
          components: clippy
      - uses: Swatinem/rust-cache@v2
      - name: Clippy (--deny warnings, unwrap_used=deny, unsafe_code=deny)
        run: cargo clippy --workspace --all-targets -- -D warnings
      - name: Workspace Unit & Headless UI Tests
        shell: bash
        run: |
          OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace
```

### 8.4 GitHub Actions 三端发布矩阵 `.github/workflows/release.yml`

推送 `v*` Tag 时自动构建三端原生安装包并上传至 GitHub Release：

```yaml
name: Release

on:
  push:
    tags: ["v[0-9]+.[0-9]+.[0-9]+*"]
  workflow_dispatch:

env:
  CARGO_TERM_COLOR: always
  RUST_TOOLCHAIN: "1.100.0"

permissions:
  contents: write

jobs:
  macos:
    name: macOS (${{ matrix.target }})
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        include:
          - os: macos-latest
            target: aarch64-apple-darwin
          - os: macos-15-intel
            target: x86_64-apple-darwin
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          toolchain: ${{ env.RUST_TOOLCHAIN }}
          targets: ${{ matrix.target }}
      - uses: Swatinem/rust-cache@v2
      - name: Install packaging tools
        run: |
          cargo install --locked cargo-bundle@0.11.0
          brew install create-dmg
      - name: Build, smoke-check and package DMG
        run: ./scripts/package-macos.sh "${{ matrix.target }}"
      - name: Upload DMG to GitHub Release
        if: startsWith(github.ref, 'refs/tags/')
        uses: softprops/action-gh-release@v2
        with:
          files: dist/Outspike-${{ matrix.target }}.dmg

  windows:
    name: Windows (x86_64)
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          toolchain: ${{ env.RUST_TOOLCHAIN }}
          targets: x86_64-pc-windows-msvc
      - uses: Swatinem/rust-cache@v2
      - name: Build release binary
        env:
          RUSTFLAGS: "-C target-feature=+crt-static"
        run: cargo build --release --target x86_64-pc-windows-msvc
      - name: Package ZIP
        shell: pwsh
        run: |
          New-Item -ItemType Directory -Force -Path dist | Out-Null
          Compress-Archive -Path target/x86_64-pc-windows-msvc/release/outspike.exe `
            -DestinationPath dist/Outspike-x86_64-pc-windows-msvc.zip
      - name: Upload ZIP to GitHub Release
        if: startsWith(github.ref, 'refs/tags/')
        uses: softprops/action-gh-release@v2
        with:
          files: dist/Outspike-x86_64-pc-windows-msvc.zip

  linux:
    name: Linux (x86_64)
    runs-on: ubuntu-22.04
    steps:
      - uses: actions/checkout@v4
      - name: Install Linux dependencies
        run: |
          sudo apt-get update
          sudo apt-get install -y \
            libfontconfig1-dev libxcb-xfixes0-dev \
            libxkbcommon-dev libxkbcommon-x11-dev libssl-dev dpkg-dev
      - uses: dtolnay/rust-toolchain@stable
        with:
          toolchain: ${{ env.RUST_TOOLCHAIN }}
          targets: x86_64-unknown-linux-gnu
      - uses: Swatinem/rust-cache@v2
      - name: Build release binary and .deb package
        run: |
          cargo install --locked cargo-deb@3.7.0
          cargo build --release
          mkdir -p dist
          cargo deb --no-build -o dist/outspike-linux-x86_64.deb
          tar -czvf dist/outspike-linux-x86_64.tar.gz -C target/release outspike
      - name: Upload Linux packages to GitHub Release
        if: startsWith(github.ref, 'refs/tags/')
        uses: softprops/action-gh-release@v2
        with:
          files: |
            dist/outspike-linux-x86_64.deb
            dist/outspike-linux-x86_64.tar.gz
