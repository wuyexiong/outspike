# Outspike — OpenLogi 全量主题系统与 macOS 系统应用图标动态切换架构及执行规格说明书 (v2.2 定稿版)

> **版本**：`v2.2.0`（融合全量 OpenLogi 57+ 主题工作台架构、`TI-BC-01..08` 边界防坑契约与基于 `gpui 0.3.0` / `gpui-component 1.0.0` / `objc2-app-kit 0.3.2` 真实源码深度审计修正的唯一权威定稿）
> **对标参考工程**：`AprilNEA/OpenLogi` (`0.9.0`) + `longbridge/gpui-kit` (`v1.0.0`)
> **目标代码库**：`outspike` (`Edition 2024`, `MSRV 1.100.0`, `gpui-kit = "1.0.0"`, `gpui = "=0.3.0"`)
> **合规红线**：全仓严格遵守 `AGENTS.md` 与 `.github/workflows/ci.yml` 门禁——Zero-Emoji 零符号越界（`U+1F000..U+1FAFF`、`U+2600..U+27BF`、`U+FE0F`，与 `scripts/check-static-gates.py` 1:1 一致）、`unsafe_code = "deny"`（全仓仅 `src/platform/app_icon.rs` 的 `NSApplication::setApplicationIconImage` 允许带 `// SAFETY:` 证明的局部 `#[expect(unsafe_code, reason = "...")]`）、`unwrap_used = "deny"`、零 Tokio、纯 `crates.io` 依赖锁表（零外部 Git 依赖）及 `OUTSPIKE_CONFIG_DIR` 测试状态隔离。

### v2.2 定稿版核心工程校准清单（相对 v2.1 全量闭环修正）

1. **消除 `ThemeRegistry` 观察者冷启动覆盖、双层 Token 脱节与圆角卡死（P0-1 / P0-3 / P1-1）**：
   - `gpui_kit::init` 注册的 `observe_global::<ThemeRegistry>` 会在 `ThemeRegistry::global_mut` 所在 turn 的 `flush_effects()` 时触发二次 `Theme::change`；明确隔离 `register_builtin_themes` 与 `apply_from_settings` 的执行边界，并严格禁用会清空内置主题的 `ThemeRegistry::watch_dir`。
   - 所有后置色彩/圆角/字号/通知覆写统一收口于单次 `Theme::update(cx, |theme| ...)`（绝不绕过 `Theme::tokens` 与 `Theme::sync_base(cx)`）；无论 `ui_radius` 为 `Some` 还是 `None`，均显式重置 `radius`、`radius_lg`、`shadow`、`window_radius`、`mono_font_size`，杜绝 `Round (12px)` 切回 `Default` 或回滚时永久卡在 `12px`。
2. **`openlogi.json` v1.0.0 Schema 迁移与 §3.2 / 轨道 2 数学全指标闭环（P0-2 / P0-6 / P1-6）**：
   - 明确列出 `OpenLogi` 旧版 `openlogi.json` 中 16 个 `gpui-kit v0.8.1` 死键到 `gpui-component 1.0.0` `ThemeConfigColors` 的 1:1 迁移对照表。
   - 校准 `Indigo Dark` `accent`（`#5B5CE6`：`5.10:1` 白字前景、`3.83:1` 对 `bg_app`、`3.05:1` 对 `bg_elevated`，全部严格 `>= 3.04:1`）、`Amber Ice Dark` `mega_bg`（`#EA580C`：`3.56:1` 达标）、Dark 5 套 `success_foreground = pal.bg_app`（`6.55:1..9.29:1`）；轨道 1 严格区分实心交互填充 `theme.colors.accent = pal.accent` / `accent_foreground = pal.accent_fg`（满足全部 57+ 主题 `>= 3.0:1` 门禁）与半透明列表/侧栏高亮 `list_active = sidebar_accent = pal.accent_soft` / `sidebar_accent_foreground = pal.text`（`12.58:1..16.99:1`）；补全轨道 2 的 24 字段确定性派生公式与 `legible_tint` 文本可读性自愈。
3. **`os.rs` 零 `unsafe` 原生化、`Cargo.toml` 最小 Feature 与 `app_icon.rs` 预览/提交通道分离（P0-5 / P1-2）**：
   - 直接调用 `gpui 0.3.0` 原生安全 API `cx.set_window_appearance(Option<WindowAppearance>)` 同步 macOS `NSAppearance`，彻底移除 `os.rs` 的 `unsafe` 代码块；`Cargo.toml` 精简为 `objc2`、`objc2-app-kit`（`std / NSApplication / NSImage / NSWorkspace`）与 `objc2-foundation`（`std / NSData / NSString`），并显式标注 `NSApplication::setApplicationIconImage` 的局部 `#[expect(unsafe_code)]` + `// SAFETY:`。
   - 拆分 `preview_dock_icon`（纯通道 1 内存 Dock 预览，零写盘，用于预览点击与取消回滚，100% 保护用户 Finder 自定义图标）、`commit_app_icon`（通道 1 + 2，仅 `Save Settings` 变更时写盘）与 `restore_on_startup`（默认图标零操作，非默认图标恢复 Dock 并在升级后缺失 `Icon\r` 时自动补写一次通道 2）。
4. **`SettingsDialog` 六出口完整事务回滚、居中响应式高度与全局快捷键隔离（P0-4 / P1-4 / P1-5）**：
   - 修复 `Dialog` 默认 `Enter` 触发 `Confirm` 静默关窗的陷阱（显式 `.on_ok(|_, _, _| false)`）；采用共享幂等 `rollback_if_uncommitted` 同步覆盖 `Cancel` 按钮、`Esc`、右上角 `X`、遮罩点击及 `window.observe_release(&form_view, ...)`（替代不可行的 `Drop`），并修正 `locale.gpui_code()` 方法名、弹窗 `.centered()` + 响应式高度夹紧，以及在弹窗打开期间拦截 `ToggleTheme` / `ToggleLocale` 防止绕过事务写盘。
5. **全工作台圆角/缩放覆盖、120Hz 主题色卡缓存与事实一致性修正（P1-3 / P2）**：
   - 明确全仓 74 处硬编码字号与 42 处硬编码圆角（涵盖 `workspace.rs`、`sidebar.rs`、`radar_grid.rs`、`inspector.rs`、`outlier_card.rs`、`metric_pill.rs`、`pack_editor_dialog.rs`、`settings_dialog.rs`）的分层接入策略；
   - 预计算 `Vec<ThemeCardEntry>` 消除每帧重复解析 57+ 主题配置；修正 `EmbeddedFiles`（保留 `fonts/*.ttf` 并新增 `icons/previews/*.png`）、`OutspikeIcons` 新增 Lucide 图标清单、`docs/ui-prototype.html` 引用、既有 `8` 组集成测试 + `3` 组单元测试基线及 `python3 scripts/check-static-gates.py` 门禁命令。

---

## 目录

1. [架构总览与跨仓库适配桥接表 (`AD-01` ~ `AD-06`)](#1-架构总览与跨仓库适配桥接表-ad-01--ad-06)
2. [非谈判工程硬契约 (`TI-BC-01` ~ `TI-BC-08`)](#2-非谈判工程硬契约-ti-bc-01--ti-bc-08)
3. [模块一：全量主题资产库规格（Outspike 5 套无绿双模 + OpenLogi + 21 套官方主题包）](#3-模块一全量主题资产库规格outspike-5-套无绿双模--openlogi--21-套官方主题包)
4. [模块二：持久化配置向后兼容演进 (`crates/outspike-storage/src/settings.rs`)](#4-模块二持久化配置向后兼容演进-cratesoutspike-storagesrcsettingsrs)
5. [模块三：WCAG 对比度自愈引擎、24 字段双轨 `OutspikePalette` 与动态几何缩放 (`src/theme.rs`)](#5-模块三wcag-对比度自愈引擎24-字段双轨-outspikepalette-与动态几何缩放-srcthemers)
6. [模块四：三态外观模式 (`Dark / Light / System`)、零 `unsafe` 原生同步与快捷键隔离 (`src/platform/os.rs`)](#6-模块四三态外观模式-dark--light--system零-unsafe-原生同步与快捷键隔离-srcplatformosrs)
7. [模块五：4 款 macOS 系统级应用图标三原语切换与防重签报错流水线 (`src/platform/app_icon.rs`)](#7-模块五4-款-macos-系统级应用图标三原语切换与防重签报错流水线-srcplatformapp_iconrs)
8. [模块六：OpenLogi 风格双页偏好设置工作台与六出口快照回滚事务 (`src/dialogs/settings_dialog.rs`)](#8-模块六openlogi-风格双页偏好设置工作台与六出口快照回滚事务-srcdialogssettings_dialogrs)
9. [分阶段实施计划（Phase 1 ~ Phase 6）与文件变更总表](#9-分阶段实施计划phase-1--phase-6与文件变更总表)
10. [单元测试、功能测试、无头 UI 测试与打包验收闭环矩阵](#10-单元测试功能测试无头-ui-测试与打包验收闭环矩阵)

---

## 1. 架构总览与跨仓库适配桥接表 (`AD-01` ~ `AD-06`)

### 1.1 总体设计目标

1. **全量复刻 OpenLogi 外观与主题能力**：
   - 内置 **57+ 款可选主题**：包含 **Outspike 5 套官方无绿品牌双模主题（10 款）** + **OpenLogi 官方明暗双模主题（2 款，迁移至 `v1.0.0` Schema）** + **`longbridge/gpui-kit@v1.0.0` 全部 21 套主题包（45+ 款，含 Catppuccin、Tokyo Night、Ayu、Gruvbox、Solarized、Flexoki、Everforest、macOS Classic 等）**，并支持启动时自动扫描加载 `<AppConfigDir>/themes/*.json` 用户自定义主题。
   - 完整对齐 OpenLogi 外观控制项：**明暗/跟随系统微缩预览窗**、**分类胶囊 + 关键词实时搜索 4 列色卡网格**、**圆角档位（`Sharp 0px / Default 6px / Round 12px`）**、**界面缩放（`90% / 100% / 110% / 125%`）** 以及 **macOS `NSAppearance` 原生标题栏明暗材质同步**。
2. **完整落地 macOS 系统级 4 款应用图标动态切换**：
   - 纳入全部 4 款高清 1024x1024 3D 图标：**`Amber Ice`（默认）**、**`Obsidian`**、**`Quartz`**、**`Cyber Prism`**。
   - 零 Git 依赖直接复用 `Cargo.lock` 中 `gpui-*` 已锁定的 `objc2 = "0.6.5"` / `objc2-app-kit = "0.3.2"` / `objc2-foundation = "0.3.2"` 实现三原语切换：**`cargo run` 开发态与 `.app` 正式包均可 1 帧实时预览 Dock 图标（零写盘）**；点击 `Save Settings` 后在可写 `.app` 包内同步持久化更新 **Finder、Launchpad 与 Spotlight** 应用图标。

### 1.2 OpenLogi (`gpui-kit v0.8.1` Git) -> Outspike (`gpui-kit 1.0.0` crates.io) 适配桥接表

| 编号 | 差异维度 | OpenLogi 原始实现 | Outspike 确定性融合方案与根因 |
| :--- | :--- | :--- | :--- |
| **AD-01** | **上游主题 JSON 来源与 Schema 对齐** | `Cargo.toml` 用 Git 锁定 `gpui-kit`，`build.rs` 跑 `cargo metadata` 去 Git 检出目录找 `themes/*.json`；`openlogi.json` 使用 `v0.8.1` 键名 | **源码实证**：1) `crates.io` 的 `gpui-component-1.0.0` 包内无 `themes/` 目录；2) `OpenLogi` 的 `openlogi.json` 含 16 个 `v0.8.1` 旧键名（`chart_1..5`、`drag_border`、`link.foreground` 等），在 `v1.0.0` 中会被静默丢弃。**方案**：将 `outspike.json`、迁移键名后的 `openlogi.json` 与 `longbridge/gpui-kit@v1.0.0/themes/` 全部 21 个 JSON 直接固化至本仓 `themes/` 目录并编译期静态嵌入，通过 Schema 零死键与 Zero-Emoji 校验；**禁用 `ThemeRegistry::watch_dir`**（其 `reload()` 会 `themes.clear()` 清空所有 `load_themes_from_str` 内置主题）。 |
| **AD-02** | **法医业务 Token 推导** | OpenLogi `Palette` 仅 13 个通用字段 | Outspike 全仓依赖 `OutspikePalette::current(cx)` 的 **24 个业务色彩字段**（含新增 `bar_base` 柱状图基线色与固定深色半透明封面叠层 Token）。**方案**：保持 `OutspikePalette::current(cx)` 零调用签名改动：轨道 1（10 款官方品牌主题）精确返回经 WCAG 校准的常量表；轨道 2（OpenLogi 与 45+ 第三方主题）按 §5.1.4 确定性映射表从自愈后的 `Theme::global(cx)` 动态派生全部 24 字段，并对用作文字前景色的 `text_sec / hot / cyan / status_ok` 应用 `legible_tint` 自愈，同时锁定照片封面叠层为高对比深色半透明底。 |
| **AD-03** | **无绿红线 vs 第三方主题** | 第三方主题原样保留绿色 | **分层策略**：1) **Outspike 5 套官方品牌主题（10 款，含默认 Cobalt）**严守原版最高标准无绿红线（`s > 0.08` 时禁止色相落入 `0.18..=0.47`）；2) **OpenLogi 及 21 套官方导入主题**忠实保留其原版艺术色彩（如 `Catppuccin`、`Tokyo Night`、`Everforest`）。 |
| **AD-04** | **`BC-10` 字号、双层 Token 投影、圆角重置与全工作台缩放** | `16px` 基准字号；末尾用 `Theme::global_mut` 直接改字段；未处理 `ui_radius: None` 重置 | **源码实证**：1) `gpui-component 1.0.0` 使用 `Theme::colors` + `Theme::tokens` + `gpui_base::Theme` 三处同步，必须经单次 `Theme::update(cx, ...)` 写入；2) `Theme::apply_config` 在 JSON 省略 `radius` 时不会重置旧值；3) `RootPlugin::prepare` 每帧已自动调用 `window.set_rem_size(cx.theme().font_size)`；4) Outspike 视图存在 74 处硬编码 `text_size(px(...))` 与 42 处硬编码 `rounded(px(...))`。**方案**：在单次 `Theme::update` 内完成轨道 1/2 覆写、恢复 `font_size = 14px * scale`、显式重置 `radius / radius_lg / shadow`、锁定 BottomRight Toast；全工作台视图分层接入 `scaled_px` / `control_radius` / `card_radius`。 |
| **AD-05** | **macOS 原生外观与图标切换依赖** | `os.rs` 手写 `unsafe` `NSAppearanceName*`；图标引入外部 Git 依赖 `AprilNEA/appicon` + Xcode 26 `actool` | **源码实证**：`gpui 0.3.0` 已原生提供零 `unsafe` 的 `cx.set_window_appearance(Option<WindowAppearance>)`（自动覆盖 macOS `NSApplication.appearance` 并在非 macOS / 测试平台为 no-op），且 `gpui_platform_macos` 已开启 `objc2-app-kit` 相关 feature。**方案**：`os.rs` 零 `unsafe` 走 `cx.set_window_appearance`；`app_icon.rs` 复用 `Cargo.lock` 既有 `objc2 = "0.6.5"` / `objc2-app-kit = "0.3.2"`（最小显式 feature：`std / NSApplication / NSImage / NSWorkspace`）与 `objc2-foundation = "0.3.2"`（`std / NSData / NSString`）；用零第三方依赖 `scripts/generate-icons.py`（`sips` + `iconutil`）从 `assets/icons/masters/` 生成全部资产。 |
| **AD-06** | **设置弹窗尺寸、六出口快照回滚与测试兼容** | 独立 OS 窗口 `WindowRegistry` (`920x640`)，点击即落盘 | 保持单窗口模态弹窗契约以 100% 兼容既有 `8` 组无头集成测试、`3` 组单元测试及 `WIN-BC-03`（`1120x640` 最小视口）：弹窗调用 **`.centered()`** + `w(px(860.0))` + 响应式夹紧主体高 `(viewport.height - 188px).clamp(280px, 420px)`；显式 `.on_ok(|_, _, _| false)` 禁止 `Enter` 误关，用共享幂等回滚闭包 + `window.observe_release` 完整覆盖全部 6 条关闭路径，且弹窗期间拦截 `ToggleTheme` / `ToggleLocale` 快捷键。 |

---

## 2. 非谈判工程硬契约 (`TI-BC-01` ~ `TI-BC-08`)

在既有 `BC-01..10` 与 `WIN-BC-01..08` 基础上，本特性强制执行以下 8 条硬契约：

- **`TI-BC-01`（原位扩展 `ThemePreference::System` 与 100% 配置向后兼容）**：
  - 直接在 `crates/outspike-storage/src/settings.rs` 原有的 `ThemePreference` 枚举上新增 `System` 变体（保持 `#[serde(rename_all = "snake_case")]` 与 `#[default] Dark`，不引入平行的冗余字段），保留 `pub window: WindowGeometry` 原字段名不变。
  - 新增字段 `theme_dark`、`theme_light`、`ui_radius`、`ui_scale`、`app_icon` 全部通过 `#[serde(default)]` 与 `AppSettings::default()` 提供缺省值，确保旧版仅含 `{"theme": "dark" | "light"}` 的 `settings.json` 零报错无损反序列化。
- **`TI-BC-02`（`ThemeRegistry` 刷新隔离、单次 `Theme::update` 投影与圆角显式重置）**：
  - `OutspikePalette::current(cx)` 保持签名不变；`apply_from_settings(settings: &AppSettings, is_isolated: bool, window: Option<&mut Window>, cx: &mut App) -> ThemeMode` 是冷启动、全局快捷键、系统明暗通知与设置页实时预览的**唯一主题应用入口**。
  - **观察者时序隔离**：`gpui_kit::init(cx)` 内部注册的 `observe_global::<ThemeRegistry>` 会在 `ThemeRegistry::global_mut` 所在 turn 结束后的 `flush_effects()` 阶段二次调用 `Theme::change`。因此：1) 桌面冷启动在 `app.run` 中先 `register_builtin_themes` + 早期 `set_app_appearance`，再在 `open_window` 回调内调用 `apply_from_settings(..., Some(window), cx)`；2) 无头测试将 `register_builtin_themes` 与 `apply_from_settings` 拆入两个独立 `cx.update(...)`；3) **绝不调用 `ThemeRegistry::watch_dir`**。
  - **单次 `Theme::update` 与显式重置**：`Theme::change` 之后必须通过**单次 `Theme::update(cx, |theme| { ... })`**（严禁使用跳过 `ThemeTokens::reconcile` 与 `Theme::sync_base` 的 `Theme::global_mut`）按序执行：轨道 1 精确直写或轨道 2 `normalize_theme_contrast` -> 恢复 `theme.font_size = px(14.0 * scale)` -> **显式设置/重置 `theme.radius`、`theme.radius_lg`、`theme.shadow`、`theme.window_radius`、`theme.mono_font_size`**（当 `settings.ui_radius` 为 `None` 时恢复活动主题声明值或基准 `6px / 10px`） -> 锁定右下角 Toast 避让 `STATUSBAR_HEIGHT + px(8.0)`。若 `window` 为 `Some(w)`，同步调用 `w.set_rem_size(theme.font_size)`（同时 `RootPlugin::prepare` 每帧亦自动对齐）。
- **`TI-BC-03`（消除面板硬编码业务色 + 锁定照片封面深色半透明叠层）**：
  - `OutspikePalette` 新增第 24 个字段 `pub bar_base: Hsla`；`src/views/inspector.rs`（约 `L976`）近 15 期视频 `BarChart` 的非爆款平时基线柱颜色必须由硬编码 RGB 改为读取 `pal.bar_base`。
  - 叠印在视频封面照片之上的角标与胶片底栏（`thumb_overlay_dark = rgba(0x0a0c_10db)`、`thumb_overlay_border = rgba(0xffff_ff29)`，以及 `src/components/metric_pill.rs` 中的 `DarkOverlay / Duration / Mined` 与 `src/components/outlier_card.rs` 中的未收藏书签底色）即使在浅色第三方主题下也**必须保持深色高不透明度半透明底 + 高对比亮字**，严禁随浅色面板反转为浅底深字导致亮色封面上文字丢失。
- **`TI-BC-04`（实心交互 `accent` vs 半透明列表/侧栏高亮严格解耦）**：
  - `gpui-component 1.0.0` 中 `Toggle`、`PopupMenuItem` 悬浮、`Button::Ghost` 悬浮及 `ButtonGroup::selected_segment` 统一配对渲染 `bg(theme.tokens.accent)` + `text_color(theme.accent_foreground)`，而 `SidebarMenuItem` 选中项与 `ListItem` 选中项使用 `sidebar_accent / list_active` + `sidebar_accent_foreground / foreground`。
  - 因此轨道 1 必须严格区分两层语义：
    1. **实心交互选中与主按钮**：`primary = accent = pal.accent`、`primary_foreground = accent_foreground = pal.accent_fg`（全部 10 款品牌主题 `accent` 相对 `bg_app` 与 `bg_elevated` 对比度严格 `>= 3.0:1`，实测 `3.05:1..18.10:1`；`Amber Ice Dark` / `Flame Dark` / `Monochrome Dark` 使用深色字 `9.11:1` / `6.26:1` / `18.10:1`，`Indigo Dark` `#5B5CE6` 配白字 `5.10:1`，`Cobalt Dark` 保持 `#3B82F6` 兼容既有回归测试）；
    2. **半透明柔和列表与侧栏选中**：`sidebar_accent = list_active = pal.accent_soft`，前景色锁定 `sidebar_accent_foreground = pal.text`（叠在深/浅底板上对比度均 `>= 12.58:1`），严禁绑定深色 `pal.accent_fg` 或低对比 `pal.accent`，彻底杜绝侧栏选中项「深底黑字」或低对比事故；
    3. **成功/状态语义前景**：Dark 5 款品牌主题下 `success_foreground = pal.bg_app`（与亮青/亮紫 `status_ok` 对比度 `6.55:1..9.29:1`），Light 5 款品牌主题下 `success_foreground = #FFFFFF`（`4.10:1..6.29:1`）。
- **`TI-BC-05`（零 `unsafe` 原生外观同步、系统外观监听与模态快捷键隔离）**：
  - `platform::os::set_app_appearance(pref, is_isolated, cx)` 直接调用 `gpui 0.3.0` 原生安全方法 `cx.set_window_appearance(Option<WindowAppearance>)` 并配合 `AtomicU8` 幂等跳过未变化写入，**零 `unsafe`、跨平台签名完全对称**。
  - `WorkspaceView::new` 注册 `window.observe_window_appearance` 并将 `Subscription` 存入 `_subscriptions`；回调经 `window.defer` 派发至 `AppStore::on_os_appearance_changed`（注：`gpui 0.3.0` 底层 `window.rs:2483` 已通过 `foreground_executor` 异步调度，双层保险杜绝双重借用）。
  - `src/actions.rs` 新增全局快捷键 `cmd-shift-l`（macOS）/ `ctrl-shift-l`（Windows / Linux）绑定 `ToggleTheme`（顶栏 `btn-toggle-theme` tooltip 同步补齐 `({PRIMARY_MOD}+Shift+L)`）。顶栏按钮与 `ToggleTheme` 动作均按当前实际生效 `store.theme_mode.is_dark()` 调用 `ThemePreference::toggle_from_effective(is_dark)`。**当 `window.has_active_dialog(cx)` 为 `true` 时，`ToggleTheme` 与 `ToggleLocale` 全局 Action 必须静默跳过**，防止在设置弹窗预览期间绕过事务直接写盘污染 `settings.json`。
- **`TI-BC-06`（最小 Feature 声明、局部 `unsafe` 证明与锁表零新增包）**：
  - 根 `Cargo.toml` 仅在 `[target.'cfg(target_os = "macos")'.dependencies]` 下声明 `app_icon.rs` 实际使用的最小集合：`objc2 = "0.6.5"`、`objc2-app-kit = "0.3.2"`（`std`、`NSApplication`、`NSImage`、`NSWorkspace`）、`objc2-foundation = "0.3.2"`（`std`、`NSData`、`NSString`），与 `gpui_platform_macos` 共享同一 `0.3.2` 实例（`Cargo.lock` 零新增外部 crate 版本；`accesskit_macos` 既有 `0.2.2` 传递依赖保持不变）。
  - `objc2-app-kit 0.3.2` 中 `NSApplication::setApplicationIconImage` 是 `pub unsafe fn`：必须在 `src/platform/app_icon.rs` 最小调用点标注 `#[expect(unsafe_code, reason = "...")]` 并附完整 `// SAFETY:` 证明（其余全仓保持零 `unsafe`）。
  - 非 macOS 平台（Windows / Linux）的 `src/platform/{os,app_icon}.rs` 必须编译为零外部依赖、签名 100% 对称的安全空实现。
- **`TI-BC-07`（严密 `.app` Bundle 探测、预览/提交/启动三原语解耦与测试隔离）**：
  - `running_macos_app_bundle()` 必须逐级核验：`exe.parent().file_name() == "MacOS"` -> `parent.file_name() == "Contents"` -> 外层目录扩展名为 `.app` -> `Contents/Info.plist` 为真实文件。
  - 处于 `#[cfg(test)]`、`OUTSPIKE_SMOKE_TEST=1` 或 `paths.is_isolated`（设置了 `OUTSPIKE_CONFIG_DIR`）时，完全跳过 AppKit 图标调用并返回 `IconApplyOutcome::SkippedIsolated`。
  - **严格解耦三条路径，杜绝预览写盘与误删 Finder 自定义图标**：
    1. `preview_dock_icon(icon, is_isolated)`（设置页卡片点击实时预览 + `Cancel / Esc` 回滚专用）：**仅走通道 1**（`setApplicationIconImage`），**绝不调用 `NSWorkspace::setIcon_forFile_options` 写磁盘 `.app`**；当在 `.app` 内回滚至默认 `AmberIce` 时仅调用 `setApplicationIconImage(None)`，100% 保护用户在 Finder 手动粘贴的自定义图标；
    2. `commit_app_icon(icon, is_isolated)`（仅用户点击 `Save Settings` 且 `draft.app_icon != initial_snapshot.app_icon` 时调用）：执行 **通道 1 + 通道 2**，检查 `setIcon_forFile_options` 返回值以优雅降级只读 DMG 卷（`/Volumes/...`）或 App Translocation；
    3. `restore_on_startup(icon, is_isolated)`（冷启动专用）：若 `icon.is_default()` 立即返回 `DefaultUnchanged`（零调用）；若 `!icon.is_default()` 先走通道 1 恢复 Dock，并仅在可写 `.app` 根目录下尚不存在 `Icon\r`（典型场景：用户覆盖升级新版 `.dmg` 替换了 `.app`）时自动补写一次通道 2，消除升级后 Dock 与 Finder 图标长期不一致的问题，且日常冷启动零写盘。
- **`TI-BC-08`（二进制体积守卫、macOS 重签名净化 + Windows `icon.ico` 6 帧守卫）**：
  - `src/assets.rs` 的 `EmbeddedFiles`（`RustEmbed`）**保留原有 `#[include = "fonts/*.ttf"]` 并仅新增 `#[include = "icons/previews/*.png"]`**（4 张 `128x128` 预览图共约 `80 KB`；Lucide SVG 图标继续由 `OutspikeIcons` 从 `gpui-kit-assets` 静态借用），**严禁将 `assets/icons/masters/*` 或 `assets/icons/*.icns`（约 `4 MB+`）打入可执行文件二进制段**。新增的 Lucide 图标（如 `Palette`）必须同步加入 `OutspikeIcons` 并通过 `src/assets.rs` 全仓扫描单测。
  - `scripts/package-macos.sh` 在注入 `Contents/Resources/Icons/*.{icns,png}` 之后、执行 `codesign --force --deep` 之前，必须执行 `rm -rf "${APP_DIR}/Icon"$'\r'` 与 `xattr -cr "${APP_DIR}"`，防止 Finder 自定义图标资源分叉导致 `codesign` 报错。
  - `scripts/generate-icons.py` 无参数直接运行（`python3 scripts/generate-icons.py`）时默认读取 4 张 1024px 母版生成全部资产，并继续产出合法的 `>= 6` 帧 PNG-in-ICO `assets/icon.ico`（通过 `python3 scripts/check-static-gates.py` 帧头校验）；在缺少 `sips`/`iconutil` 的非 macOS 环境中通过 Pillow 生成 PNG/ICO 并保留已有 `.icns` 不破坏提交产物。

---

## 3. 模块一：全量主题资产库规格（Outspike 5 套无绿双模 + OpenLogi + 21 套官方主题包）

### 3.1 仓库静态主题目录结构与 `v1.0.0` Schema 迁移契约

```text
themes/
├── outspike.json          # Outspike 5 套官方无绿高对比品牌主题（10 个 Dark/Light 变体，默认激活 Cobalt）
├── openlogi.json          # 迁移自 OpenLogi/crates/openlogi-desktop/themes/openlogi.json（已将 16 个 v0.8.1 旧键升级至 v1.0.0 Schema）
└── upstream/              # 同步自 longbridge/gpui-kit@v1.0.0/themes/（21 个主题包，45+ 个变体，通过 Schema 零死键 + Zero-Emoji 校验）
    ├── adventure.json
    ├── alduin.json
    ├── asciinema.json
    ├── aurora.json
    ├── ayu.json
    ├── catppuccin.json
    ├── everforest.json
    ├── fahrenheit.json
    ├── flexoki.json
    ├── gruvbox.json
    ├── harper.json
    ├── hybrid.json
    ├── jellybeans.json
    ├── kibble.json
    ├── macos-classic.json
    ├── mellifluous.json
    ├── molokai.json
    ├── solarized.json
    ├── spaceduck.json
    ├── tokyonight.json
    └── twilight.json
```

#### `openlogi.json` 必做 `gpui-kit v0.8.1 -> v1.0.0` 键名迁移表

实测 `OpenLogi/crates/openlogi-desktop/themes/openlogi.json` 含有 16 个在 `gpui-component 1.0.0` `ThemeConfigColors` 中已改名或移除的旧键，迁入 `themes/openlogi.json` 时必须按以下映射 1:1 升级（否则会被 `serde` 静默丢弃并触发 §10 零死键单测失败）：

| `OpenLogi (v0.8.1)` 旧键名 | `gpui-component 1.0.0` 合法键名 | 备注 |
| :--- | :--- | :--- |
| `chart_1` .. `chart_5` | `chart.1` .. `chart.5` | 5 个图表色键全部由下划线改为点分 |
| `chart_bullish` / `chart_bearish` | `chart.bullish` / `chart.bearish` | 点分命名 |
| `description_list_label.background` / `.foreground` | `description_list.label.background` / `.foreground` | 拆分 `description_list.label` 层级 |
| `drag_border` | `drag.border` | 点分命名 |
| `link.foreground` / `link.hover.foreground` / `link.active.foreground` | `link` / `link.hover` / `link.active` | 去除尾部 `.foreground` |
| `progress_bar.background` | `progress.bar.background` | 点分命名 |
| `slider.bar.background` | `slider.background` | 去除中间 `.bar` |
| `tiles.background` | *(删除)* | `gpui-component 1.0.0` 已移除 `tiles` 令牌 |

> **上游 21 套主题同步校验**：从 `longbridge/gpui-kit` tag `v1.0.0` 拉取 `themes/*.json` 至 `themes/upstream/` 后，必须一次性通过：1) `ThemeConfigColors` 零未知死键单测；2) `python3 scripts/check-static-gates.py` Zero-Emoji 校验。

### 3.2 Outspike 5 套官方无绿双模品牌主题色值矩阵（WCAG 2.1 全指标数学验算定稿版）

与 `docs/ui-prototype.html` 视觉基因对齐，并经 Python sRGB 相对亮度全量验算：
- **严格零绿红线**：全部 10 款主题所有 24 个字段在 `s > 0.08` 时零色相落入绿色禁区 `0.18..=0.47`；
- **全表面 `>= 4.5:1` 文本可读性**：全部 10 款主题的 `text`、`text_sec`、`text_muted` 在 `bg_app`、`bg_sidebar`、`bg_panel`、`bg_card`、`bg_elevated` **全部 5 层表面**对比度严格 `>= 4.54:1`（`4.55:1..5.75:1`，无须二次自愈漂移）；
- **实心交互 `accent` 对比度全达标**：全部 10 款主题的 `accent` 相对 `bg_app` 与 `bg_elevated` 对比度严格 `>= 3.04:1`（`3.05:1..18.10:1`），`accent_fg` 对 `accent` 除 `Cobalt Dark` 保留既有回归测试锁定的 `#3B82F6`（`3.68:1` 大号粗体 CTA）外，其余 9 款全部严格 `>= 5.0:1`（其中 `Indigo Dark` 校准为 `#5B5CE6`，白字 `5.10:1`、`bg_elevated` 对比 `3.05:1`）；
- **徽章与状态高对比度**：全部 `spike_badge_bg / fg` 对比度 `>= 5.02:1`；`Amber Ice Dark` `mega_bg` 校准为 `#EA580C`（配白字 `3.56:1`，修复原 `#F97316` 仅 `2.80:1` 的瑕疵）；全部 5 款 Dark 主题 `success_foreground = bg_app`（与 `status_ok` 对比度 `6.55:1..9.29:1`）；
- **固定封面照片深色叠层**：全部 10 款品牌主题共享 `thumb_overlay_dark = #0A0C10DB`、`thumb_overlay_border = #FFFFFF29`。

#### Dark 模式 5 套官方校准色值

| Token 字段 | `Outspike Cobalt Dark` (默认) | `Outspike Amber Ice Dark` (图标同款) | `Outspike Indigo Dark` (电光紫) | `Outspike Flame Dark` (珊瑚橙) | `Outspike Monochrome Dark` (极简曜石) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `bg_app` | `#0C0E12` | `#0B0C0F` | `#0B0C10` | `#0C0D10` | `#09090B` |
| `bg_sidebar` | `#101318` | `#0F1116` | `#0F1016` | `#111217` | `#0E0E11` |
| `bg_panel` | `#141820` | `#14161D` | `#141620` | `#16181F` | `#131317` |
| `bg_card` | `#171C25` | `#171A22` | `#181A26` | `#191C24` | `#17171C` |
| `bg_elevated` | `#1E2530` | `#1F232E` | `#202334` | `#222631` | `#202027` |
| `border` | `#252D3B` | `#282E3C` | `#292D42` | `#2B303D` | `#27272F` |
| `text` | `#EEF2F7` | `#F1F3F7` | `#EEF0F8` | `#F2F1F0` | `#FAFAFA` |
| `text_sec` | `#9AA6BA` | `#9CA5B8` | `#98A0BE` | `#A2A6B3` | `#A1A1AA` |
| `text_muted` (全表 `>=4.54:1`) | `#7F8EA3` | `#808BA0` | `#828AA8` | `#868D9E` | `#8A8A95` |
| `accent` (`primary`) | `#3B82F6` | `#F59E0B` | `#5B5CE6` | `#FF5A36` | `#F4F4F5` |
| `accent_hover` | `#2563EB` | `#D97706` | `#4F46E5` | `#EA431F` | `#D4D4D8` |
| `accent_fg` (`primary_fg`) | `#FFFFFF` | `#0B0C0F` | `#FFFFFF` | `#0C0D10` | `#09090B` |
| `accent_soft` (`list/sidebar`) | `#3B82F624` | `#F59E0B26` | `#5B5CE629` | `#FF5A3626` | `#F4F4F51F` |
| `hot` | `#FF5A36` | `#FF6B2C` | `#FF5A36` | `#FF5A36` | `#FF5A36` |
| `mega_bg` (白字 `>=3.23:1`) | `#FF5226` | `#EA580C` | `#F43F5E` | `#FF3B1D` | `#FF5226` |
| `streak_bg` / `streak_fg` | `#FBBF24` / `#090B0E` | `#FBBF24` / `#090B0E` | `#FBBF24` / `#090B0E` | `#FBBF24` / `#090B0E` | `#FBBF24` / `#090B0E` |
| `spike_badge_bg` / `fg` | `#2563EB` / `#FFFFFF` | `#0369A1` / `#FFFFFF` | `#4F46E5` / `#FFFFFF` | `#B45309` / `#FFFFFF` | `#27272A` / `#FAFAFA` |
| `cyan` | `#38BDF8` | `#38BDF8` | `#38BDF8` | `#38BDF8` | `#38BDF8` |
| `status_ok` | `#38BDF8` | `#38BDF8` | `#818CF8` | `#38BDF8` | `#38BDF8` |
| `bar_base` | `#3B4559` | `#2E475C` | `#383D56` | `#3B4252` | `#3F3F46` |

#### Light 模式 5 套官方校准色值

| Token 字段 | `Outspike Cobalt Light` (默认) | `Outspike Amber Ice Light` | `Outspike Indigo Light` | `Outspike Flame Light` | `Outspike Monochrome Light` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `bg_app` | `#F3F5F8` | `#F5F5F7` | `#F4F4F9` | `#F6F5F4` | `#F6F6F7` |
| `bg_sidebar` | `#EBEEF3` | `#ECEEF2` | `#ECECF4` | `#EEECEA` | `#EDEDF0` |
| `bg_panel` | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` |
| `bg_card` | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` |
| `bg_elevated` | `#F1F4F9` | `#F2F4F8` | `#F1F2F9` | `#F3F2F0` | `#F3F3F6` |
| `border` | `#D7DDE8` | `#DADFE8` | `#D8DAF0` | `#DEDAD5` | `#DCDCE2` |
| `text` | `#111620` | `#13161C` | `#121324` | `#181615` | `#09090B` |
| `text_sec` | `#4E5A6E` | `#525B6A` | `#505472` | `#5C5752` | `#52525B` |
| `text_muted` (全表 `>=5.07:1`) | `#596579` | `#5C6474` | `#5B607B` | `#66605B` | `#5B5B64` |
| `accent` (`primary`) | `#2563EB` | `#B45309` | `#4F46E5` | `#C83212` | `#18181B` |
| `accent_hover` | `#1D4ED8` | `#92400E` | `#4338CA` | `#9A240B` | `#27272A` |
| `accent_fg` (`primary_fg`) | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` |
| `accent_soft` (`list/sidebar`) | `#2563EB1A` | `#D977061C` | `#4F46E51A` | `#EA431F1A` | `#18181B14` |
| `hot` | `#EA431F` | `#EA580C` | `#E11D48` | `#C83212` | `#EA431F` |
| `mega_bg` (白字 `>=4.31:1`) | `#E03E1A` | `#C2410C` | `#E11D48` | `#DC2626` | `#E03E1A` |
| `streak_bg` / `streak_fg` | `#FBBF24` / `#090B0E` | `#FBBF24` / `#090B0E` | `#FBBF24` / `#090B0E` | `#FBBF24` / `#090B0E` | `#FBBF24` / `#090B0E` |
| `spike_badge_bg` / `fg` | `#2563EB` / `#FFFFFF` | `#0369A1` / `#FFFFFF` | `#4F46E5` / `#FFFFFF` | `#B45309` / `#FFFFFF` | `#18181B` / `#FFFFFF` |
| `cyan` | `#0284C7` | `#0284C7` | `#0284C7` | `#0284C7` | `#0284C7` |
| `status_ok` | `#0284C7` | `#0284C7` | `#4F46E5` | `#0284C7` | `#0284C7` |
| `bar_base` | `#94A3B8` | `#94A3B8` | `#94A3B8` | `#94A3B8` | `#A1A1AA` |

---

## 4. 模块二：持久化配置向后兼容演进 (`crates/outspike-storage/src/settings.rs`)

保持 `outspike-storage` 零 GPUI 依赖，真实对接现有 `AppSettings`（保留 `pub window: WindowGeometry` 与 `#[serde(rename_all = "snake_case")]`）。特别注意：`ThemePreference` 绝不使用静态盲猜的 `System -> Light` 切换，而是提供基于当前实际生效深浅色状态的 `toggle_from_effective(is_currently_dark: bool)`，确保 OS 处于浅色且配置为 `System` 时点击顶栏月亮按钮能正确切入 `Dark`：

```rust
pub const DEFAULT_DARK_THEME_NAME: &str = "Outspike Cobalt Dark";
pub const DEFAULT_LIGHT_THEME_NAME: &str = "Outspike Cobalt Light";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemePreference {
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::System];

    /// Inverts the currently rendered effective appearance (`TI-BC-05`).
    #[must_use]
    pub const fn toggle_from_effective(is_currently_dark: bool) -> Self {
        if is_currently_dark {
            Self::Light
        } else {
            Self::Dark
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiScale {
    Small,
    #[default]
    Normal,
    Large,
    ExtraLarge,
}

impl UiScale {
    pub const ALL: [Self; 4] = [Self::Small, Self::Normal, Self::Large, Self::ExtraLarge];

    #[must_use]
    pub const fn percent(self) -> u16 {
        match self {
            Self::Small => 90,
            Self::Normal => 100,
            Self::Large => 110,
            Self::ExtraLarge => 125,
        }
    }

    #[must_use]
    pub const fn factor(self) -> f32 {
        match self {
            Self::Small => 0.90,
            Self::Normal => 1.00,
            Self::Large => 1.10,
            Self::ExtraLarge => 1.25,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppIcon {
    #[default]
    AmberIce,
    Obsidian,
    Quartz,
    Prism,
}

impl AppIcon {
    pub const ALL: [Self; 4] = [Self::AmberIce, Self::Obsidian, Self::Quartz, Self::Prism];

    #[must_use]
    pub const fn is_default(self) -> bool {
        matches!(self, Self::AmberIce)
    }

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::AmberIce => "amber_ice",
            Self::Obsidian => "obsidian",
            Self::Quartz => "quartz",
            Self::Prism => "prism",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub proxy_url: String,
    pub locale: Locale,
    pub theme: ThemePreference,
    pub theme_dark: String,
    pub theme_light: String,
    pub ui_radius: Option<u8>,
    pub ui_scale: UiScale,
    pub app_icon: AppIcon,
    pub window: WindowGeometry,
}
```

- `AppSettings::default()` 中：`theme_dark = DEFAULT_DARK_THEME_NAME.to_owned()`、`theme_light = DEFAULT_LIGHT_THEME_NAME.to_owned()`、`ui_radius = None`、`ui_scale = UiScale::Normal`、`app_icon = AppIcon::AmberIce`。
- `load_settings_from` 消毒守卫：若手工编辑 `settings.json` 导致 `theme_dark` / `theme_light` 为空白字符串，自动回填默认主题名；`ui_radius` 限制在 `0..=16` 像素范围内（超出则 clamp 至 `16`）。
- 同步更新 `crates/outspike-storage/tests/storage_suite.rs`（约 `L385`）的 `AppSettings { ... }` 结构体字面量，补上 `..AppSettings::default()` 并新增旧版 JSON 兼容与全字段往返单测。

---

## 5. 模块三：WCAG 对比度自愈引擎、24 字段双轨 `OutspikePalette` 与动态几何缩放 (`src/theme.rs`)

### 5.1 主题注册、`ThemeRegistry` 刷新隔离与单次 `Theme::update` 双轨流水线

```mermaid
flowchart LR
    A["Phase A (app.run / 独立 cx.update)\nregister_builtin_themes(paths, cx)"] --> B["flush_effects() 排空\nobserve_global(ThemeRegistry)"]
    B --> C["Phase B (open_window / 下次 cx.update)\napply_from_settings(settings, is_isolated, window, cx)"]
    C --> D["platform::os::set_app_appearance\n(零 unsafe cx.set_window_appearance + AtomicU8)"]
    D --> E["解析 effective ThemeMode\n并同步 light_theme/dark_theme 后 Theme::change"]
    E --> F["单次 Theme::update(cx, |theme| ...)"]
    F --> G{"命中 Outspike\n10 款官方品牌主题?"}
    G -- "是 (轨道 1)" --> H1["直写 gpui::rgb(...) 精确 Hsla\naccent=pal.accent / sidebar_accent=pal.accent_soft\nsidebar_accent_fg=pal.text / Dark success_fg=bg_app"]
    G -- "否 (轨道 2)" --> H2["normalize_theme_contrast(theme)\n文本 >=4.5:1 + accent >=3.0:1\n+ TI-BC-04 半透明前景解耦"]
    H1 --> I["统一恢复/重置:\nfont_size=14px*scale + 显式重置 radius/radius_lg\n+ BottomRight Toast -> 自动 reconcile tokens + sync_base"]
    H2 --> I
    I --> J["window.set_rem_size(font_size)\n+ refresh_windows()"]
```

#### 5.1.1 `register_builtin_themes(paths: &AppPaths, cx: &mut App)` 与观察者隔离 (`TI-BC-02`)

1. 在 `src/lib.rs` 以及全部无头测试 helper（`tests/headless_ui_suite.rs::mount_isolated_workspace_with_size` 与 `src/lib.rs` 内部 3 组 `#[gpui_kit::test]` 单元测试）中，于 `gpui_kit::init(cx)` 之后立即调用；
2. 通过 `ThemeRegistry::global_mut(cx).load_themes_from_str(...)` 依次静态注册 `outspike.json`、`openlogi.json` 与 `upstream/*.json`（全部 21 个文件）；
3. 非隔离环境（`!paths.is_isolated`）下，若 `<AppConfigDir>/themes` 存在 `.json` 文件，按文件名排序读取并调用 `load_themes_from_str` 加载用户自定义主题（单文件解析失败仅记 `tracing::warn!`，绝不阻塞启动；**绝不调用会清空 `self.themes` 的 `ThemeRegistry::watch_dir`**）；
4. **刷新屏障**：
   - 桌面运行时：`app.run` 完成 `register_builtin_themes` + 早期 `set_app_appearance` + 创建 `GlobalStore` 后调用 `gpui_kit::open_window(...)`，并在 `open_window` 回调首行调用 `theme::apply_from_settings(&settings, paths.is_isolated, Some(window), cx)`（此时 `register_builtin_themes` 触发的 `observe_global::<ThemeRegistry>` 早已在 `flush_effects` 中排空，不会覆盖后置覆写）；
   - 无头测试：`cx.update(|cx| { gpui_kit::init(cx); theme::register_builtin_themes(&paths, cx); ... });` 与后续 `cx.update(|cx| { theme::apply_from_settings(&settings, true, None, cx); ... });` 分属两个独立 `cx.update` 块。

#### 5.1.2 `apply_from_settings(settings, is_isolated, window, cx) -> ThemeMode`（单次 `Theme::update` 契约）

1. 先调用 `platform::os::set_app_appearance(settings.theme, is_isolated, cx)`，确保当 `settings.theme == ThemePreference::System` 时读到的是真实 OS 外观而非旧强制覆写；
2. 解析 `resolved_mode`：`System` 时取 `window.as_deref().map(Window::appearance).unwrap_or_else(|| cx.window_appearance()).into()`；
3. 从 `ThemeRegistry::global(cx)` 解析 `settings.theme_light`（回退 `DEFAULT_LIGHT_THEME_NAME`）与 `settings.theme_dark`（回退 `DEFAULT_DARK_THEME_NAME`），将 `Rc<ThemeConfig>` 写入 `Theme::global_mut(cx).{light_theme, dark_theme}` 后调用 `Theme::change(resolved_mode, None, cx)`；
4. **紧接着在单次 `Theme::update(cx, |theme| { ... })` 内完成全部覆写**（自动触发 `ThemeTokens::reconcile`、`Theme::sync_base(cx)` 与 `cx.refresh_windows()`）：
   - **轨道 1（命中 10 款 Outspike 官方品牌主题名）**：直接以 `OutspikePalette::named(theme_name)` 中的 `gpui::rgb(...)` / `gpui::rgba(...)` 常量覆写 `theme.colors`（不跑会带来 HSL 浮点舍入漂移的 `normalize_theme_accent`），同时严守 `TI-BC-04`：
     - `accent = pal.accent`、`accent_foreground = pal.accent_fg`（`>= 3.0:1` 实心选中填充，供 `Toggle` / `PopupMenuItem` / `Button::Ghost` / `ButtonGroup::selected_segment` 使用）；
     - `list_active = pal.accent_soft`、`list_active_border = pal.accent`；
     - `sidebar_accent = pal.accent_soft`、`sidebar_accent_foreground = pal.text`（`12.58:1..16.99:1`）；
     - `success = pal.status_ok`、`green = pal.status_ok`、`green_light = pal.cyan`、`chart_bullish = pal.status_ok`、`success_foreground = if resolved_mode.is_dark() { pal.bg_app } else { rgb(0x00ff_ffff).into() }`；
     - `button_success = pal.accent`、`button_success_hover = pal.accent_hover`、`button_success_active = pal.accent_hover`、`button_success_foreground = pal.accent_fg`。
   - **轨道 2（OpenLogi 与 45+ 款第三方主题 WCAG 自愈 + `TI-BC-04` 解耦）**：
     - `normalize_theme_text_contrast(theme)`：确保 `foreground`、`popover_foreground`、`muted_foreground` 在 `background`、`group_box`、`popover`、`secondary` 上严格 `>= 4.5:1`；
     - `normalize_theme_accent(theme)`：确保非文本交互选中填充 `theme.colors.accent` 相对 `background` 与 `secondary` 达到 `>= 3.0:1`，且 `theme.colors.accent_foreground` 相对 `theme.colors.accent` 达到 `>= 4.5:1`；
     - `TI-BC-04` 半透明前景解耦：对 `sidebar_accent` 与 `list_active`，若 `a < 0.5`，先与 `sidebar` / `list` 做 alpha 合成得到真实视觉底色，再强制校准 `sidebar_accent_foreground` 相对合成底色 `>= 4.5:1`。
   - **显式重置 `font_size`、`radius`、`radius_lg`、`shadow`、`window_radius`、`mono_font_size` 与 Toast 锚点**：
     - `theme.font_size = px(DESKTOP_BASE_FONT_SIZE.as_f32() * settings.ui_scale.factor())`；
     - `theme.mono_font_size = px(13.0 * settings.ui_scale.factor())`；
     - `theme.radius` / `theme.radius_lg` 按以下规则**无条件赋值**（彻底消除 `apply_config` 省略字段导致的旧圆角残留）：
       - `Some(0)` -> `radius = px(0.0)`, `radius_lg = px(0.0)`；
       - `Some(r)` -> `let r_f = f32::from(r.min(16)); radius = px(r_f); radius_lg = px((r_f + 2.0).min(16.0));`（即 `12px` 档对应 `radius = 12px`, `radius_lg = 14px`）；
       - `None` -> `radius = active_config.radius.map_or(CONTROL_RADIUS, |v| px(v as f32))`、`radius_lg = active_config.radius_lg.map_or(px(10.0), |v| px(v as f32))`；
     - `theme.shadow = active_config.shadow.unwrap_or(true)`；`theme.window_radius = active_config.window_radius.map_or(px(0.0), |v| px(v as f32))`；
     - `theme.notification.placement = Anchor::BottomRight`；`theme.notification.margins.bottom = STATUSBAR_HEIGHT + px(8.0)`。
5. 若调用方传入 `Some(w)`，立即调用 `w.set_rem_size(Theme::global(cx).font_size)`；返回 `resolved_mode`。
6. 保留 `pub fn apply_outspike_theme(mode: ThemeMode, cx: &mut App)` 作为轻量兼容包装（内部构造默认设置并委托给 `apply_from_settings`），避免外部或既有单元测试大面积破坏。

#### 5.1.3 轨道 2：`ThemeColor -> OutspikePalette` 24 字段确定性派生映射表

当 `OutspikePalette::current(cx)` 命中轨道 2（非 10 款 Outspike 品牌主题）时，基于已通过 `normalize_theme_contrast` 的 `t = &Theme::global(cx).colors` 严格按以下映射派生全部 24 字段（确保表面层次清晰且所有用于文字前景的彩色 Token 严格 `>= 4.5:1`）：

| `OutspikePalette` 字段 | 轨道 2 派生来源与回退规则 | 可读性 / 层次保障 |
| :--- | :--- | :--- |
| `bg_app` | `t.background` | 主窗口画布底色 |
| `bg_sidebar` | `t.sidebar`（若与 `bg_app` 亮度差 `< 0.015`，Dark 微降/微升 `0.02`，Light 微降 `0.03`） | 防止侧栏与主区糊成一片 |
| `bg_panel` | `t.popover`（若与 `bg_app` 完全相同，则取 `t.group_box` 或向对比方向偏移 `0.025`） | 面板/筛选栏独立表面 |
| `bg_card` | `t.group_box`（若与 `bg_app` 亮度差 `< 0.015`，取 `bg_panel`） | 卡片表面与画布可区分 |
| `bg_elevated` | `t.secondary`（若与 `bg_card` 亮度差 `< 0.015`，取 `t.muted`） | 次级指标条/缓存卡片层 |
| `border` | `t.border` | 1px 分隔线 |
| `text` | `t.foreground` | 正文主色（已校验 `>= 4.5:1`） |
| `text_sec` | `legible_tint(t.foreground.mix(t.muted_foreground, 0.35), bg_app, bg_card)` | 次级文字稳定处于主字与弱字之间且 `>= 4.5:1` |
| `text_muted` | `t.muted_foreground` | 已由 `normalize_theme_text_contrast` 保证 `>= 4.5:1` |
| `accent` / `accent_hover` / `accent_fg` | `t.primary` / `t.primary_hover` / `best_fg_on(t.primary, t.primary_foreground)` | `best_fg_on` 优先原前景，不足 `4.5:1` 时选白/黑最高对比 |
| `accent_soft` | `t.primary.opacity(if is_dark { 0.16 } else { 0.11 })` | 柔和半透明高亮底（配合 `pal.text`） |
| `hot` | `legible_tint(t.danger, bg_app, bg_elevated)` | 用于异常增速/报错/投流警示文字，严格 `>= 4.5:1` |
| `mega_bg` | 将 `t.danger` 调整至与 `#FFFFFF` 对比度 `>= 3.5:1`（`MetricPill::MegaOutlier` 白字底） | 杜绝浅红/亮橙白字发虚 |
| `streak_bg` / `streak_fg` | `t.warning`（或保底 `#FBBF24`） / `best_fg_on(streak_bg, t.warning_foreground)` | 保证连爆胶囊 `>= 4.5:1` |
| `spike_badge_bg` / `spike_badge_fg` | `t.primary` / `best_fg_on(t.primary, t.primary_foreground)` | 保证爆款倍数胶囊 `>= 4.5:1` |
| `cyan` | `legible_tint(t.cyan, bg_app, bg_elevated)` | 用于延迟/缓存大小读数文字，严格 `>= 4.5:1` |
| `status_ok` | `legible_tint(t.success, bg_app, bg_elevated)` | 用于验真通过/测速 OK 文字，严格 `>= 4.5:1` |
| `bar_base` | `t.muted_foreground.opacity(if is_dark { 0.45 } else { 0.55 })` 与 `bg_elevated` 合成 | 柔和中性平时柱，突出 `pal.hot` 爆款柱 |
| `thumb_overlay_dark` / `thumb_overlay_border` | 恒定 `rgba(0x0a0c_10db)` / `rgba(0xffff_ff29)` | `TI-BC-03` 照片封面高对比深色叠层锁死 |

### 5.2 `UiScale` 与 `ui_radius` 全工作台动态几何契约（防止 `125%` 裁字与半残圆角）

源码实证：`gpui-component-1.0.0/src/root.rs:981` 的 `RootPlugin::prepare` 每帧已自动执行 `window.set_rem_size(cx.theme().font_size)`；但当前 Outspike 视图共有 **74 处硬编码 `.text_size(px(...))`**（仅 `inspector.rs` 就占 48 处）与 **42 处硬编码 `.rounded(px(...))`**（`inspector.rs` 占 26 处），以及 6 个固定像素高度常量。必须采取**基准恒等 + 全视图分层接入**策略：

1. **保留全部 `100%` 基准常量（默认档零回归）**：
   - `TITLEBAR_HEIGHT (46px)`、`STATUSBAR_HEIGHT (27px)`、`DESKTOP_BASE_FONT_SIZE (14px)`、`TOPBAR_CONTROL_HEIGHT (30px)`、`FILTER_CONTROL_HEIGHT (28px)`、`FORM_CONTROL_HEIGHT (32px)`、`PRIMARY_CTA_HEIGHT (34px)`、`SIDEBAR_ITEM_HEIGHT (34px)`、`CONTROL_RADIUS (6px)` 原样保留为 `pub const Pixels`，保证 `UiScale::Normal` (`100%`) + `ui_radius: None` 时与既有全部 8 组集成测试 + 3 组单元测试像素级 100% 恒等。
2. **动态缩放与圆角辅助函数（`src/theme.rs`）**：
   - `pub fn ui_scale_factor(cx: &App) -> f32`：由 `(Theme::global(cx).font_size / DESKTOP_BASE_FONT_SIZE).clamp(0.90, 1.25)` 无状态推导；
   - `pub fn scaled_px(base: Pixels, cx: &App) -> Pixels`（及 `scaled_f32(base: f32, cx: &App) -> Pixels`）：`100%` 档精确返回原值，其他档返回 `px((base * factor).round())`；
   - `pub fn control_radius(cx: &App) -> Pixels`：返回 `Theme::global(cx).radius`（`Sharp = 0px` / `Default = 6px` / `Round = 12px`）；
   - `pub fn card_radius(cx: &App) -> Pixels`：返回 `Theme::global(cx).radius_lg`（`Sharp = 0px` / `Default = 10px` / `Round = 14px`）；
   - `pub fn pill_radius(base: f32, cx: &App) -> Pixels`：当 `Theme::global(cx).radius == px(0.0)` 时返回 `px(0.0)`（呼应 `gpui-component` `Theme::radius_full()` 的全员直角哲学），否则按 `control_radius` 比例映射。
3. **全工作台视图分层接入清单**：
   - **`src/views/workspace.rs`**：顶栏控件高度使用 `scaled_px(TOPBAR_CONTROL_HEIGHT, cx)`（TitleBar 总高随 `scaled_px(TITLEBAR_HEIGHT, cx)` 适配，避免 `125%` 档下 `Input/Button` 纵向裁字）、配额/代理胶囊圆角与小字号接入 `control_radius(cx)` / `scaled_f32`、底栏高度与字号接入 `scaled_px`。
   - **`src/views/sidebar.rs`**：行高 `min_h(scaled_px(SIDEBAR_ITEM_HEIGHT, cx))`、底部 CTA 高度 `scaled_px(PRIMARY_CTA_HEIGHT, cx)` 与圆角 `control_radius(cx)`、计数徽章 `pill_radius`。
   - **`src/views/radar_grid.rs` & `src/components/outlier_card.rs` & `src/components/metric_pill.rs`**：筛选栏 7 个 `fixed_select_box` 槽位宽高按 `scaled_px` 缩放；`CardLayoutMetrics::from_card_width_and_scale(card_w, ui_scale, card_radius)` 联动卡片文字、行高、`card_radius(cx)` 与封面 `top_radius`（`Sharp` 时 `0px`）；`MetricPill` 接入 `pill_radius`。
   - **`src/views/inspector.rs`**：将 48 处 `.text_size(px(...))` 与 26 处 `.rounded(px(...))` 通过本地辅助 `rt.fs(base)` / `rt.r_ctrl` / `rt.r_card` 批量收敛，使右侧主拆解工作台的文字字号与圆角档位与全局 100% 联动。
   - **`src/dialogs/settings_dialog.rs` & `src/dialogs/pack_editor_dialog.rs`**：表单控件高度按 `scaled_px(FORM_CONTROL_HEIGHT, cx)`、卡片圆角按 `control_radius(cx)` / `card_radius(cx)`。

---

## 6. 模块四：三态外观模式 (`Dark / Light / System`)、零 `unsafe` 原生同步与快捷键隔离 (`src/platform/os.rs`)

### 6.1 `Cargo.toml` 精确 macOS 目标依赖与最小 Feature 矩阵

实测 `Cargo.lock` 中 `gpui_platform_macos 0.3.0` 已依赖并启用 `objc2 = "0.6.5"`、`objc2-app-kit = "0.3.2"`（含 `NSApplication / NSImage / NSWorkspace` 等）与 `objc2-foundation = "0.3.2"`（含 `NSData / NSString` 等）。根 `Cargo.toml` 仅显式声明 `src/platform/app_icon.rs` 实际直接使用的最小 feature 子集（零新增锁表包，不引入未使用的 `NSAppearance` / `NSRunningApplication`）：

```toml
[target.'cfg(target_os = "macos")'.dependencies]
objc2 = "0.6.5"
objc2-app-kit = { version = "0.3.2", default-features = false, features = [
    "std",
    "NSApplication",
    "NSImage",
    "NSWorkspace",
] }
objc2-foundation = { version = "0.3.2", default-features = false, features = [
    "std",
    "NSData",
    "NSString",
] }
```

### 6.2 零 `unsafe` 幂等 `NSAppearance` 同步、外观监听与快捷键隔离

1. **零 `unsafe` 原生窗口外观同步 (`src/platform/os.rs`)**：
   - 使用 `static LAST_APPLIED_APPEARANCE: AtomicU8 = AtomicU8::new(u8::MAX);` 记录上次写入的模式码（`0 = Dark, 1 = Light, 2 = System`）；若与目标一致则直接 `return`；
   - 若处于 `cfg!(test)`、`is_isolated` 或 `OUTSPIKE_SMOKE_TEST=1`，直接返回；
   - 直接调用 **`gpui 0.3.0` 原生安全接口 `cx.set_window_appearance(...)`**（`gpui-0.3.0/src/app.rs:2073`，在 macOS 底层设置 `NSApplication.appearance`，在 Windows / Linux / `TestPlatform` 为无害 no-op）：
     - `ThemePreference::System` -> `cx.set_window_appearance(None)`；
     - `ThemePreference::Light` -> `cx.set_window_appearance(Some(WindowAppearance::Light))`；
     - `ThemePreference::Dark` -> `cx.set_window_appearance(Some(WindowAppearance::Dark))`。
   - 全文件**零 `unsafe`、零 `#[cfg]` 签名分叉**。
2. **窗口级 OS 外观观察者 (`src/views/workspace.rs`)**：
   - 在 `WorkspaceView::new` 中保存 `subscriptions.push(window.observe_window_appearance(|window, cx| { window.defer(cx, |window, cx| { GlobalStore::get(cx).update(cx, |store, cx| store.on_os_appearance_changed(window, cx)); }); }));`；
   - `AppStore::on_os_appearance_changed` 仅在 `self.settings.theme == ThemePreference::System` 时调用 `theme::apply_from_settings(&self.settings, self.paths.is_isolated, Some(window), cx)` 并同步 `self.theme_mode` 与发射 `StoreEvent::ThemeChanged`。
3. **全局快捷键补齐与模态弹窗隔离 (`src/actions.rs` / `src/lib.rs` / `src/views/workspace.rs`)**：
   - `src/actions.rs` 新增 `KeyBinding::new(platform_shortcut!("shift-l"), ToggleTheme, None)`；
   - `src/views/workspace.rs` 的 `btn-toggle-theme` tooltip 更新为 `format!("{} ({PRIMARY_MOD}+Shift+L)", locale.pick("Toggle Dark / Light Theme", "切换深色 / 浅色主题"))`；
   - `src/lib.rs` 中 `ToggleTheme` 与 `ToggleLocale` 改为与 `ExportCsv / ExportJson` 一致的延迟守卫：
     ```rust
     cx.on_action(move |_: &actions::ToggleTheme, cx: &mut App| {
         cx.defer(move |cx| {
             let blocked_by_dialog = win_handle
                 .update(cx, |_, window, cx| window.has_active_dialog(cx))
                 .unwrap_or(false);
             if !blocked_by_dialog {
                 GlobalStore::get(cx).update(cx, AppStore::toggle_theme);
             }
         });
     });
     ```
     确保设置弹窗预览期间按 `Cmd+Shift+L` 或 `Cmd+L` 不会绕过回滚事务提前写盘。

---

## 7. 模块五：4 款 macOS 系统级应用图标三原语切换与防重签报错流水线 (`src/platform/app_icon.rs`)

### 7.1 4 款锁定母版映射与 `scripts/generate-icons.py` 生成管线

1. **母版 1:1 视觉核验归档映射**（已视觉实图核验无误）：
   - `docs/outspike-icon-g-1024.png`（暗黑圆角底座 + 左侧双枚冰青磨砂块 + 右侧琥珀流光高柱，与现役 `assets/icon.png` 同源） -> `assets/icons/masters/amber_ice-1024.png`（`AppIcon::AmberIce`，默认）；
   - `docs/outspike-icon-a-1024.png`（暗黑哑光底座 + 3 枚内凹黑曜石胶囊 + 切面琥珀晶柱） -> `assets/icons/masters/obsidian-1024.png`（`AppIcon::Obsidian`）；
   - `docs/outspike-icon-a-plus-1024.png`（暗黑哑光底座 + 3 枚银白石英磨砂胶囊 + 切面琥珀晶柱） -> `assets/icons/masters/quartz-1024.png`（`AppIcon::Quartz`）；
   - `docs/outspike-icon-n-1024.png`（碳纤暗纹内凹底座 + 2 枚烟熏方块 + 青碧霓虹棱镜高柱） -> `assets/icons/masters/prism-1024.png`（`AppIcon::Prism`）。
2. **升级 `scripts/generate-icons.py`**：
   - 无参数直接运行（`python3 scripts/generate-icons.py`）时默认读取 `assets/icons/masters/{amber_ice,obsidian,quartz,prism}-1024.png`（废弃旧版无参回退到 2D 雷达几何绘图的逻辑；保留传入单文件 `<source.png>` 仅覆盖默认主图标的向后兼容）：
     - 默认主图标（`amber_ice`）：输出 `assets/icon.png` (`512x512`)、`assets/icon.icns`（10 尺寸 Apple ICNS，macOS）、`assets/icon.ico`（6 帧 `16/32/48/64/128/256` PNG-in-ICO，严守 `WIN-BC-02`）；
     - 备选系统图标包：`assets/icons/{obsidian,quartz,prism}.icns`（macOS 下由 `sips` + `iconutil` 生成并纳入版本控制；非 macOS 若缺少 `iconutil` 则跳过 `.icns` 重建而不破坏仓库内已提交的 `.icns`）；
     - 设置页高清预览图：`assets/icons/previews/{amber_ice,obsidian,quartz,prism}.png`（`128x128` 抗锯齿 PNG）；
   - `src/assets.rs` 的 `EmbeddedFiles` 严格保留 `#[include = "fonts/*.ttf"]` 并仅新增 `#[include = "icons/previews/*.png"]`，绝不嵌入 `masters/` 或 `*.icns`（`TI-BC-08`）。

### 7.2 预览 / 提交 / 启动三原语逻辑 (`src/platform/app_icon.rs`)

1. **`running_macos_app_bundle() -> Option<PathBuf>`**：
   - 严格核验 `std::env::current_exe()` 位于 `<Bundle>.app/Contents/MacOS/<bin>` 且 `<Bundle>.app/Contents/Info.plist` 为真实文件（`TI-BC-07`）。
2. **图像解析顺序（零相对路径依赖）**：
   - 优先读取 `<Bundle>.app/Contents/Resources/Icons/<slug>.icns`（若为 `.app` 且存在）；
   - 其次在 `#[cfg(debug_assertions)]` 开发态读取 `Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("assets/icons/masters/{slug}-1024.png"))`（不依赖进程当前工作目录）；
   - 最终回退读取编译期嵌入的 `EmbeddedFiles::get(&format!("icons/previews/{slug}.png"))`，通过 `NSData::with_bytes(&bytes)` + `NSImage::initWithData(NSImage::alloc(), &data)` 构造 `NSImage`。
3. **受控 `unsafe` 隔离辅助函数**：
   - `set_live_dock_image(mtm: MainThreadMarker, img: Option<&NSImage>)`：在最小作用域标注 `#[expect(unsafe_code, reason = "NSApplication::setApplicationIconImage is marked unsafe in objc2-app-kit 0.3.2 due to nullable parameter annotation")]` 与完整 `// SAFETY:` 证明（已持有 `MainThreadMarker`，Apple 文档明确支持传 `Some(&NSImage)` 替换或 `None` 还原默认应用图标）。
4. **三大公开原语**：
   - **`preview_dock_icon(icon: AppIcon, is_isolated: bool) -> IconApplyOutcome`（设置页点击预览 & Cancel 回滚专用，纯通道 1，零写盘）**：
     - 隔离/测试/冒烟态 -> `SkippedIsolated`；
     - 若 `icon.is_default()` 且 `running_macos_app_bundle().is_some()` -> `set_live_dock_image(mtm, None)`（立即还原 `.app` 原生/用户自定义图标，**绝不调用 `NSWorkspace`**）；
     - 若 `icon.is_default()` 且处于 `cargo run` 开发态 -> 加载 `amber_ice` 图像执行 `set_live_dock_image(mtm, Some(&amber_img))`，避免开发态传 `None` 退化为终端默认黑框图标；
     - 若 `!icon.is_default()` -> 加载对应图像执行 `set_live_dock_image(mtm, Some(&img))`，返回 `AppliedToLiveDockOnly`。
   - **`commit_app_icon(icon: AppIcon, is_isolated: bool) -> IconApplyOutcome`（仅 `Save Settings` 且图标变更时调用，通道 1 + 通道 2）**：
     - 先执行 `preview_dock_icon(icon, is_isolated)` 完成 1 帧实时 Dock 切换；
     - 若 `let Some(bundle_path) = running_macos_app_bundle()`：调用 `NSWorkspace::sharedWorkspace().setIcon_forFile_options(if icon.is_default() { None } else { Some(&img) }, &ns_bundle_path, NSWorkspaceIconCreationOptions::empty())`；
     - 返回 `true` -> `AppliedToBundleAndDock`；返回 `false`（如只读 `/Volumes/Outspike` DMG 或 App Translocation）-> 记录 `tracing::info!` 并优雅降级返回 `AppliedToLiveDockOnly`。
     - *macOS 现实说明*：Finder 图标通常即时刷新，而固定在 Dock 栏的应用退出后可能沿用 Dock 图标缓存直至下次 Dock 刷新，属于 macOS 系统固有行为。
   - **`restore_on_startup(icon: AppIcon, is_isolated: bool) -> IconApplyOutcome`（冷启动专用）**：
     - 隔离/测试/冒烟态 -> `SkippedIsolated`；
     - 若 `icon.is_default()` -> 立即返回 `DefaultUnchanged`（零 AppKit 调用，100% 保护用户 Finder 手动粘贴图标）；
     - 若 `!icon.is_default()` -> 若处于 `.app` 且 `<Bundle>.app/Icon\r` 缺失（典型场景：覆盖升级新版 `.dmg` 替换了 `.app`），调用一次 `commit_app_icon(icon, is_isolated)` 修复 Finder/Launchpad 持久化图标；若 `Icon\r` 已存在或处于 `cargo run` 开发态，仅调用 `preview_dock_icon(icon, is_isolated)`（日常冷启动零写盘）。

### 7.3 `scripts/package-macos.sh` 注入与重签名净化

在 `scripts/package-macos.sh` 的 `plutil` 步骤之后、`codesign` 步骤之前插入（使用脚本仓库根目录相对路径）：

```bash
# 2b. Bundle alternate macOS .icns and 128x128 Retina icon previews
rm -rf "${APP_DIR}/Contents/Resources/Icons"
mkdir -p "${APP_DIR}/Contents/Resources/Icons"
cp assets/icons/*.icns "${APP_DIR}/Contents/Resources/Icons/"
cp assets/icons/previews/*.png "${APP_DIR}/Contents/Resources/Icons/"

# 2c. TI-BC-08: Strip any leftover custom Finder icon resource fork before codesign
rm -rf "${APP_DIR}/Icon"$'\r'
xattr -cr "${APP_DIR}"
```

---

## 8. 模块六：OpenLogi 风格双页偏好设置工作台与六出口快照回滚事务 (`src/dialogs/settings_dialog.rs`)

### 8.1 `1120x640` 居中安全视口、实时双语订阅与 `BC-07` 契约

- **`WIN-BC-03` 最小窗口尺寸与 `125%` 缩放安全约束**：
  - 实测 `gpui-component 1.0.0` 未调用 `.centered()` 的 `Dialog` 默认顶部下移 `view_size.height / 10`（`640px` 下浪费顶部 `64px`）。因此 `SettingsDialog` 必须：
    - 调用 **`.centered()`** 垂直居中；
    - 外框宽度：`w((window.viewport_size().width - px(48.0)).min(px(860.0)))`；
    - 双栏主体动态夹紧高度：`let body_h = (window.viewport_size().height - px(188.0)).clamp(px(280.0), px(420.0));`（在 `1120x640` + `125%` 缩放下确保弹窗 Header + 主体 + Footer 完整落在视口内、底部 `Cancel / Save` 按钮绝不溢出裁切）；
    - 内部采用左侧 `184px` 导航栏 + 右侧 `flex_1().h_full().overflow_y_scroll()` 独立纵向滚动内容区，底部固定 `Cancel` (`cancel-settings`) / `Save Settings` (`save-settings`) 操作栏。
- **`BC-07` 幂等状态与全量实时双语刷新**：
  - 所有 `Entity<InputState>`（`api_key_input`、`proxy_input`、`theme_search_input`）与 `Entity<SettingsFormView>` 严格在 `window.open_dialog` **之前**创建并移入可重入闭包，使用 `Cell::new(true)` 单次焦点守卫与外部点击 `window.blur(cx)` 失焦；
  - `open_dialog` 渲染闭包每帧动态读取 `cx.global::<GlobalStore>().read(cx).locale`；
  - `SettingsFormView` 订阅 `StoreEvent::LocaleChanged(next_locale)`：同步更新 `self.locale = *next_locale`，调用 `set_placeholder(...)` 刷新 3 个 `InputState` 的占位提示，并 `cx.notify()`，确保弹窗标题、左侧导航、表单标签、占位文案、清缓存确认框与底部按钮当帧完整切换双语；
  - 系统凭据库提示标签统一复用 `outspike_core::i18n::os_credential_vault_name(locale)`（对齐 `WIN-BC-08`），清缓存 `open_alert_dialog` 内仅持 `WeakEntity<SettingsFormView>`（不延长 `SettingsFormView` 生命周期以保证 `observe_release` 及时触发）。

### 8.2 双页导航结构、120Hz 主题色卡缓存与控件 ID 契约

1. **导航项 1：`General & Network`（`settings-nav-general`，默认激活页）**：
   - 完整保留 `settings-api-key`、`settings-proxy-uri`、`btn-test-proxy-ping`、`btn-open-logs-folder`、`btn-clear-local-cache` 全部既有 ID、尺寸与二次确认清缓存逻辑；
   - 新增界面语言切换分段胶囊（`settings-locale-en` / `settings-locale-zh`），**既有 8 组无头集成回归测试 100% 零改动通过**。
2. **导航项 2：`Appearance & Icon`（`settings-nav-appearance`，1:1 OpenLogi 外观页）**：
   - **Appearance Mode**：`Light` (`mode-card-light`)、`Dark` (`mode-card-dark`)、`Follow System` (`mode-card-system`) 三张微缩桌面窗口预览卡片 + 单选指示点；
   - **Color Theme**：
     - 顶部 `[All]` (`theme-filter-all`)、`[Outspike]` (`theme-filter-outspike`)、`[Light]` (`theme-filter-light`)、`[Dark]` (`theme-filter-dark`) 过滤胶囊 + 右侧 `200px` 实时搜索框 (`settings-theme-search`)；
     - **120Hz 预计算色卡缓存与确定性排序**：在 `SettingsFormView::new` 初始化时一次性从 `ThemeRegistry::global(cx)` 构建 `Vec<ThemeCardEntry>`（包含 `name`、`slug`、`mode`、`bucket`、`swatch: { bg, primary, foreground }`），`render()` 阶段仅做 O(N) 内存过滤，零每帧 `ThemeConfig` 重复解析；显式按桶排序 **`Outspike (10)` -> `OpenLogi (2)` -> `Upstream (45+)` -> `User`**（过滤掉框架自带的无品牌 `Default Light / Default Dark`，或置底），并对 `theme-card-<slug>` 做冲突去重后缀保护；
     - 4 列主题色卡网格：展示 `bg + primary + foreground` 微缩色条、主题名与 `Light/Dark` 标签；点击浅色卡更新 `theme_light` 预览槽，点击深色卡更新 `theme_dark` 预览槽，若当前模式为显式相反明暗态则同步切至该卡片对应的明暗态以便所点即所得；若当前为 `System` 模式则保留 `System` 仅更新对应明暗槽位。
   - **Application Icon**（`cfg!(target_os = "macos")` 显示）：4 张图标选择卡片（`icon-card-amber_ice`、`icon-card-obsidian`、`icon-card-quartz`、`icon-card-prism`），内含 `64x64` 圆角高清预览图（显式在 `gpui::img("icons/previews/<slug>.png")` 元素自身调用 `.rounded(px(14.0))` 严守 `BC-09`）+ 选中高亮边框；
   - **Corner Radius**：`Sharp (0px)` (`radius-opt-sharp`) / `Default` (`radius-opt-default`) / `Round (12px)` (`radius-opt-round`) 三段按钮组；
   - **Interface Scale**：`90%` (`scale-opt-90`) / `100%` (`scale-opt-100`) / `110%` (`scale-opt-110`) / `125%` (`scale-opt-125`) 四段按钮组。

### 8.3 实时预览与六出口 `initial_snapshot` 原子快照回滚契约

针对 `gpui-component 1.0.0` `Dialog` 的全部真实生命周期（`Confirm` / `Cancel` 按钮 / `Esc` / 右上角 `X` / 遮罩点击 / 命令式 `window.close_dialog`），严格执行以下确定性状态机：

1. **打开弹窗捕获快照与共享守卫**：
   - `open_settings_dialog` 启动时记录 `initial_snapshot: AppSettings = store.settings.clone()`，并创建 `committed = Rc::new(Cell::new(false))` 与 `rolled_back = Rc::new(Cell::new(false))`；
   - 构造唯一共享幂等回滚闭包 `rollback_if_uncommitted(window, cx)`：仅当 `!committed.get() && !rolled_back.replace(true)` 时执行完整恢复：
     - 将 `initial_snapshot` 写回 `AppStore`（含 `locale`、`theme`、`theme_dark`、`theme_light`、`ui_radius`、`ui_scale`、`app_icon`）；
     - 调用 **`gpui_kit::component::set_locale(initial_snapshot.locale.gpui_code())`** 与 `theme::apply_from_settings(&initial_snapshot, is_isolated, Some(window), cx)` 1 帧恢复原主题、原字号缩放与原圆角；
     - 若预览期间改动过 `app_icon`，调用 **`platform::app_icon::preview_dock_icon(initial_snapshot.app_icon, is_isolated)`**（纯通道 1，零写盘，绝不破坏用户原有 Finder 自定义图标）；
     - 发射 `StoreEvent::LocaleChanged` / `StoreEvent::ThemeChanged` 通知整窗重绘；磁盘 `settings.json` 与 `.app/Icon\r` 全程零写入。
2. **弹窗内交互 = 内存态实时预览（零写盘）**：
   - 用户在 `Appearance & Icon` 页点击模式、主题卡、圆角、缩放或语言胶囊时，调用 `store.preview_settings_in_memory(draft_settings, Some(window), cx)` 更新内存态并即时重绘整窗；
   - 点击图标卡片时仅更新预览态并调用 **`platform::app_icon::preview_dock_icon(new_icon, is_isolated)`** 实时预览 Dock 图标（**零写盘**）。
3. **点击 `Save Settings` (`save-settings`) = 原子提交落盘**：
   - 置 `committed.set(true)`；将 API Key、Proxy URI、Locale 及全部外观与图标字段调用 `store.commit_all_settings(...)` 原子写入 `settings.json` 与密钥存储；
   - 若 `committed_settings.app_icon != initial_snapshot.app_icon`，此时才调用 **`platform::app_icon::commit_app_icon(committed_settings.app_icon, is_isolated)`** 同步写入通道 1 + 通道 2；
   - 关闭弹窗并弹出保存成功通知。
4. **全 6 条非保存关闭出口 100% 闭环**：
   - **禁止 `Enter` 意外关窗**：在 `dialog` 上显式设置 **`.on_ok(|_, _, _| false)`**（阻断 `gpui-base` 默认 `Enter -> Confirm -> true` 直接跳过 `on_cancel` 关窗）；
   - **自定义 `Cancel` 按钮 (`cancel-settings`)**：`on_click` 中先调用 `rollback_if_uncommitted(window, cx)`，再 `window.close_dialog(cx)`；
   - **`Esc` / 右上角 `X` / 点击遮罩 (`.overlay_closable(true)`)**：挂载 `.on_cancel(move |_, window, cx| { rollback(window, cx); true })` 与 `.on_close(move |_, window, cx| rollback(window, cx))`，1 帧即时回滚；
   - **命令式 `window.close_dialog(cx)` / `close_all_dialogs(cx)`**：在 `open_settings_dialog` 中注册 **`window.observe_release(&form_view, cx, move |_, window, cx| rollback(window, cx)).detach()`** 兜底（当弹窗退出动画结束释放 `SettingsFormView` 时自动触发幂等回滚）。

---

## 9. 分阶段实施计划（Phase 1 ~ Phase 6）与文件变更总表

| 阶段 | 阶段目标 | 涉及文件 | 准出验证条件 |
| :--- | :--- | :--- | :--- |
| **Phase 1** | **全量主题 JSON 固化（含 `openlogi.json` v1.0 键迁移）与 4 款图标资产生成** | `themes/outspike.json`, `themes/openlogi.json`, `themes/upstream/*.json`, `assets/icons/masters/*.png`, `scripts/generate-icons.py`, `assets/icons/*.icns`, `assets/icons/previews/*.png`, `assets/icon.{png,icns,ico}`, `src/assets.rs` | 57+ 主题 JSON 就绪且通过 `v1.0.0` Schema 零死键 + Zero-Emoji 门禁；无参运行 `python3 scripts/generate-icons.py` 产出 4 款 `.icns` + `128x128` 预览 PNG + 6 帧 `assets/icon.ico`；`EmbeddedFiles` 保留 `fonts/*.ttf` 并仅新增 `icons/previews/*.png`；`OutspikeIcons` 补齐 `Palette` 等新图标并通过 `src/assets.rs` 扫描单测。 |
| **Phase 2** | **存储配置 Schema 原位向后兼容升级** | `crates/outspike-storage/src/{settings,lib}.rs`, `crates/outspike-storage/tests/storage_suite.rs` | `cargo test -p outspike-storage` 全绿（含 `storage_suite.rs` 字面量升级、旧版 `{"theme":"light"}` 反序列化兼容、`toggle_from_effective` 真值表、空白主题名消毒、`ui_radius` 夹紧与全字段原子落盘往返单测）。 |
| **Phase 3** | **WCAG 自愈引擎、24 字段双轨 `OutspikePalette` 与全工作台动态缩放/圆角** | `src/theme.rs`, `src/views/{inspector,radar_grid,sidebar,workspace}.rs`, `src/components/{metric_pill,outlier_card}.rs`, `src/dialogs/pack_editor_dialog.rs` | `register_builtin_themes`、`apply_from_settings`（单次 `Theme::update` + 显式重置圆角）、轨道 1 精确直写、轨道 2 24 字段派生 + `legible_tint` + `TI-BC-04` 解耦、`pal.bar_base`、照片封面深色叠层锁定、全工作台 `scaled_px / control_radius / card_radius` 全部跑通；57+ 主题全量对比度单测全绿。 |
| **Phase 4** | **零 `unsafe` 原生 `NSAppearance`、三原语 `AppIcon`、快捷键与弹窗守卫** | `Cargo.toml`, `src/actions.rs`, `src/platform/{mod,os,app_icon}.rs`, `src/lib.rs`, `src/states/app_store.rs`, `src/views/workspace.rs` | `cargo tree -i gpui` 唯一 `0.3.0`；`cargo tree -i objc2-app-kit@0.3.2` 聚合唯一且 `Cargo.lock` 零新增第三方包；`os.rs` 零 `unsafe` 走 `cx.set_window_appearance`；`app_icon.rs` 拆分 `preview_dock_icon / commit_app_icon / restore_on_startup`；`Cmd+Shift+L` / `Ctrl+Shift+L` + 弹窗拦截守卫 + `src/lib.rs` 3 组单元测试通过。 |
| **Phase 5** | **`ChoiceCard`、居中响应式双页偏好设置与六出口快照回滚** | `src/components/{mod,choice_card}.rs`, `src/dialogs/settings_dialog.rs` | 双页设置弹窗在 `1120x640` / `1088x640` 的 `100%` 与 `125%` 缩放下均零裁切；预计算 57+ 主题色卡缓存与分桶排序、4 款图标纯通道 1 实时预览 + 保存提交、圆角/缩放、弹窗内双语（含占位符与凭据库名）实时刷新、`.on_ok(|_, _, _| false)` 禁 `Enter` 误关及 6 条关闭出口快照完整回滚全部就绪。 |
| **Phase 6** | **打包脚本加固、双语文档同步与全链路验收闭环** | `scripts/package-macos.sh`, `tests/headless_ui_suite.rs`, `README.md`, `README.zh-CN.md` | 既有 8 组集成测试 + 新增双页设置/回滚/`125%` 缩放无头回归测试全绿；`README.md` / `README.zh-CN.md` 同步；CI 全套门禁 + Metal 首帧冒烟 + `Outspike.app` / `.dmg` 严格签名打包 100% 通过。 |

---

## 10. 单元测试、功能测试、无头 UI 测试与打包验收闭环矩阵

提交 commit 前必须在 `OUTSPIKE_CONFIG_DIR="$(mktemp -d)"` 隔离态下一次性通过以下 7 项硬门禁：

1. **主题库完整性、校准对比度与零浮点漂移单测 (`src/theme.rs`)**：
   - 校验全部 23 个内置主题 JSON 文件（`outspike` + 迁移后的 `openlogi` + 21 个 `upstream`）在 `gpui-component 1.0.0` `ThemeConfigColors` 中**零未知颜色死键**；
   - 校验 `Outspike` 10 款官方品牌主题全部 24 个 `OutspikePalette` Token 在 `s > 0.08` 时色相绝不落入 `0.18..=0.47`（严格无绿），`text / text_sec / text_muted` 在全部 5 层背景表面对比度 `>= 4.5:1`，`Cobalt Dark / Light` 下 `Theme::global(cx).colors.{primary,success,green}` 与 `gpui::rgb(...)` 精确 `PartialEq` 相等，全部 10 款主题实心 `accent` 相对 `bg_app / bg_elevated` 对比度 `>= 3.0:1`，`Indigo Dark` (`>= 5.0:1`) 与 `Amber Ice Dark / Flame Dark / Monochrome Dark` (`>= 6.2:1`) 按钮字对比度达标，`Amber Ice Dark` `mega_bg` 白字 `>= 3.5:1`，Dark 5 款 `success_foreground` 对 `status_ok` `>= 6.5:1`，全部 10 款 `sidebar_accent_foreground` 对半透明 `sidebar_accent` 合成底 `>= 12.5:1`；
   - 遍历 `ThemeRegistry` 全部 57+ 款已注册主题，断言应用后正文与 `muted_foreground` 文本对比度 `>= 4.5:1`、交互选中填充 `theme.colors.accent` 相对底色对比度 `>= 3.0:1`、`accent_foreground` 与半透明 `sidebar_accent_foreground` 可读、轨道 2 的 `text_sec / hot / cyan / status_ok` 文本对比度 `>= 4.5:1`、照片叠层 `thumb_overlay_dark` 恒为深色高对比底、`Round (12px)` -> `Default (None)` 正确复位 `radius = 6px`（并同步至 `gpui_base::Theme` 滚动条投影）、`14px * scale` 字号基准与右下角 Toast 边距不丢失；
   - 验证冷启动 `register_builtin_themes` 后触发 `flush_effects()` 再执行 `apply_from_settings` 时，后置覆写不被 `observe_global::<ThemeRegistry>` 冲掉。
2. **存储兼容与平台路径边界单测 (`outspike-storage` & `src/platform/app_icon.rs`)**：
   - 旧版仅含 `{"theme": "light"}` 的 JSON 无损加载；`ThemePreference::toggle_from_effective(true/false)` 真值校验；空白主题名回填与 `ui_radius` 夹紧；全字段往返持久化一致；
   - `running_macos_app_bundle` 对标准 `.app/Contents/MacOS/outspike`、缺失 `Info.plist` 的伪目录与 `target/debug/outspike` 边界判定准确；`restore_on_startup` 对 `AmberIce` 返回 `DefaultUnchanged`；隔离态下 `preview_dock_icon / commit_app_icon / restore_on_startup` 均返回 `SkippedIsolated`；4 张内嵌 `128x128` 预览 PNG 非空且解码尺寸严格为 `128x128`。
3. **无头 UI 端到端交互、缩放几何与六出口快照回滚回归测试 (`tests/headless_ui_suite.rs` & `src/lib.rs`)**：
   - 既有 **`8` 组**无头集成测试（`tests/headless_ui_suite.rs`）与 **`3` 组**无头单元测试（`src/lib.rs`，含 `1120x640` / `1088x640` 最小尺寸与 `Cobalt` 精确色值断言）零退化 100% 通过；
   - 新增双页设置中心与外观缩放端到端测试：
     - 在 `1120x640` 最小窗口的 `100%` 与 `125%` 缩放下打开设置弹窗，断言弹窗上下边界完整位于视口内、底部 `Cancel / Save` 按钮可见可点，且工作台 TitleBar 与 FilterBar 在 `125%` + 简体中文下零重叠越界；
     - 弹窗内切换 `English / 简体中文`，断言弹窗标题、左侧导航、输入框 placeholder 与底部按钮当帧刷新；
     - **`Enter` 防误关与快捷键隔离**：在主题搜索框聚焦按 `Enter` 断言弹窗保持打开；弹窗打开时触发 `ToggleTheme` / `ToggleLocale` 断言不提前改写磁盘 `settings.json`；
     - **回滚路径**：切至 `Appearance & Icon` 页，修改模式、点击 `"Catppuccin"` / `"Outspike Amber Ice Dark"` 色卡、切换 `Round (12px)` 圆角与 `110%` 缩放及 `Obsidian` 图标，验证工作台实时重绘后分别测试：1) 点击 `Cancel`；2) 按 `Esc`；3) 在 `set_reduce_motion(true)` 下命令式调用 `window.close_dialog(cx)`（验证 `observe_release` 兜底）；断言工作台主题、`font_size`、`radius`（回落至 `6px` 而非卡在 `12px`）、`app_icon` 100% 恢复至打开前快照且 `settings.json` 未被改写；
     - **提交路径**：再次修改外观与图标并点击 `Save Settings`，断言关闭后状态保留且 `settings.json` 原子落盘一致；验证弹窗关闭后按 `Cmd+Shift+L` / `Ctrl+Shift+L` 全局快捷键正确反转当前生效明暗主题。
4. **依赖树与锁表纯净度校验 (`BC-01` & `TI-BC-06`)**：
   - `cargo tree -i gpui` 仅解析出单一 `gpui v0.3.0`，`cargo tree -i gpui-pre` 为空；
   - `cargo tree -i objc2-app-kit@0.3.2` 验证 `outspike` 与 `gpui_platform_macos` 共用同一 `0.3.2` 实例，且 `Cargo.lock` 零新增任何外部 crate 版本条目。
5. **CI 1:1 静态门禁（Zero-Emoji + Windows ICO 6 帧 + Fmt + Pedantic Clippy）**：
   - 运行 `python3 scripts/check-static-gates.py` 校验全仓 tracked + untracked 文本文件（含本文档 `docs/THEME_AND_ICON_SWITCHING_SPEC.md` 及全部 `themes/**/*.json`）零命中 `[\U0001F000-\U0001FAFF\U00002600-\U000027BF\U0000FE0F]`，且 `assets/icon.ico` 含 `>= 6` 帧有效 PNG 载荷；
   - `cargo fmt --all -- --check` 零差异；
   - `cargo clippy --workspace --all-targets -- -D warnings` 零警告；
   - `OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace` 全绿。
6. **Metal 首帧 GPU 冒烟校验 (`WIN-BC-05`)**：
   - `OUTSPIKE_SMOKE_TEST=1 OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo run` 输出 `OUTSPIKE_SMOKE_OK`。
7. **macOS 生产包重编译与严格签名核验**：
   - `./scripts/package-macos.sh` 成功生成 `Outspike.app` 与 `dist/Outspike-aarch64-apple-darwin.dmg`；
   - 验证 `Outspike.app/Contents/Resources/Icons/` 下备选 `.icns` 与 `128x128` `.png` 完整存在，且 `codesign --verify --deep --strict target/aarch64-apple-darwin/release/bundle/osx/Outspike.app` 零错误通过。
