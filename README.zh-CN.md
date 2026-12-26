<div align="center">

<img src="crates/ui/assets/icons/powertoys.svg" width="76" height="76" alt="RustToys Logo" />

# RustToys

**使用 Rust、Slint 与原生 Win32 API 打造的轻量级 Windows 11 桌面实用工具集**

[![Latest Release](https://img.shields.io/github/v/release/Aiubg/RustToys?style=flat-square&logo=github)](https://github.com/Aiubg/RustToys/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20(x64)-0078D4?style=flat-square&logo=windows)](https://github.com/Aiubg/RustToys/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![License](https://img.shields.io/github/license/Aiubg/RustToys?style=flat-square)](LICENSE)

[English](README.md) | **简体中文**

[下载与安装](#下载与安装) · [实用程序](#实用程序与默认快捷键) · [界面预览](#界面预览) · [编译与运行](#编译与运行)

<br />

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/home-zh-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home-zh-light.png" />
  <img src="docs/screenshots/home-zh-light.png" width="880" alt="RustToys 设置主页" />
</picture>

</div>

---

**RustToys** 灵感源自 [Microsoft PowerToys](https://github.com/microsoft/PowerToys)，将窗口置顶、屏幕测量、屏幕取色、本地 Windows OCR 文字提取、快捷键指南与 GPU 硬件加速鼠标工具集成于单个轻量的系统托盘程序中，采用原生 Windows 11 Fluent 视觉风格，支持子设置快速搜索与便携模式。

## 界面预览

<table>
  <tr>
    <td align="center" width="38%">
      <img src="docs/screenshots/shortcut-guide.png" height="360" alt="快捷键指南" />
      <br />
      <sub><b>快捷键指南</b> — 屏幕侧边停靠，支持搜索与固定常用组合键</sub>
    </td>
    <td align="center" width="32%">
      <img src="docs/screenshots/color-editor.png" height="300" alt="颜色编辑器" />
      <br />
      <sub><b>颜色选取器</b> — 五档色阶、历史色板与多格式一键复制</sub>
    </td>
    <td align="center" width="30%">
      <img src="docs/screenshots/tray-flyout.png" height="360" alt="托盘快速访问" />
      <br />
      <sub><b>托盘浮层</b> — 快速访问工具与实时开关管理</sub>
    </td>
  </tr>
</table>

<details>
<summary>展开查看浅色与深色主题对比</summary>
<br />
<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/home-zh-light.png" alt="RustToys 浅色主题" />
      <br />
      <sub>浅色主题</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/home-zh-dark.png" alt="RustToys 深色主题" />
      <br />
      <sub>深色主题</sub>
    </td>
  </tr>
</table>
</details>

## 下载与安装

前往 [Releases 页面下载最新的 Windows x64 版本](https://github.com/Aiubg/RustToys/releases/latest)，下列三个分发包任选其一即可。升级前，请先从系统托盘退出正在运行的 RustToys。

| 安装包 | 适用场景 |
| --- | --- |
| `RustToys-<tag>-x64-setup.exe` | 可选择仅为当前用户安装，或为电脑上的所有用户安装。 |
| `RustToys-<tag>-x64.msi` | 通过 Windows Installer 为电脑上的所有用户安装。 |
| `RustToys-<tag>-x64-portable.zip` | 完整解压后运行 `RustToys.exe`，配置文件保存在解压目录中。 |

两种安装程序均支持简体中文和英文，桌面快捷方式与开始菜单快捷方式默认不勾选，可按需开启。每个版本均附带 `SHA256SUMS.txt` 用于校验文件完整性。

## 实用程序与默认快捷键

在**主页**中使用开关启用工具，点击名称即可进入详细设置。系统托盘中的**所有程序**与主页共享开关状态与排序方式，快速访问和快捷方式汇总仅展示已启用的工具。

| 工具 | 默认快捷键 | 功能说明 |
| --- | --- | --- |
| **窗口置顶器** | `Win + Ctrl + T` | 置顶或取消置顶活动窗口，支持自定义主题色边框。 |
| **颜色选取器** | `Win + Shift + C` | 带像素放大镜的屏幕取色，并打开颜色编辑器。 |
| **屏幕标尺** | `Win + Ctrl + Shift + M` | 框选区域或自动检测边缘间距，精确测量屏幕像素。 |
| **快捷键指南** | `Win + Shift + /` | 屏幕侧边停靠面板，随时搜索并固定 Windows 与 RustToys 快捷键。 |
| **文本提取器** | `Win + Ctrl + Shift + T` | 单击取词或框选屏幕区域，通过本地 Windows OCR 识别并复制文字。 |
| **查找我的鼠标** | 连按两次左侧 `Ctrl` | GPU 加速聚光灯与由外向内/由内向外聚焦动画，快速定位鼠标。 |
| **鼠标荧光笔** | `Win + Shift + H` | 开关 GPU 聚光灯、点击圆形高亮或扩散波纹。 |
| **鼠标指针十字准星** | `Win + Alt + P` | 显示或隐藏以鼠标指针为中心的全屏十字准星。 |
| **唤醒** | 在设置中启用 | 无限期或限时保持电脑唤醒，可选同时保持屏幕常亮。 |

唤醒、鼠标荧光笔和鼠标指针十字准星默认关闭，三项鼠标实用工具可独立控制。

### 窗口与鼠标工具

- **窗口置顶器**支持跟随 Windows 主题色或自定义边框颜色，可调节不透明度、粗细、圆角、声音提示，并支持按进程名排除应用。
- **查找我的鼠标**基于 Direct3D 11 + Direct2D + DirectComposition 硬件渲染与 `DwmFlush` VSync 时钟驱动，聚焦/散开动画与指针追踪全程顺滑跟手（不支持硬件加速时自动回退 GDI 渲染）。支持连按左/右 `Ctrl` 或晃动鼠标触发。
- **鼠标荧光笔**支持聚光灯、圆形突出显示与波纹模式（支持拖动跟随与右键脉冲）；**鼠标指针十字准星**支持调节准星颜色、边框、粗细、中心半径与不透明度。

### 颜色选取器

取色时滚动鼠标滚轮可放大像素，快捷键与快速访问共享同一套激活行为（取色并打开编辑器 / 仅打开编辑器 / 仅取色复制）。

编辑器会在取色位置附近弹出，展示五档明暗色阶和最近选取的历史颜色，单击即可复制 `HEX`、`RGB`、`HSL`、`HSV` 或 `CMYK` 格式。

### 屏幕标尺

1. 通过快速访问或快捷键启动标尺，使用工具栏或 `Ctrl + 1` 至 `Ctrl + 4` 切换**边界**、**间距**、**水平**和**垂直**模式。
2. 拖动鼠标框选区域，或悬停自动检测边缘。间距模式下滚动滚轮可按 15 步进调节边缘检测容差。
3. 单击或松开左键即可复制结果并返回工具栏；按住 `Shift` 可在屏幕上固定多组测量线。
4. 按 `Esc` 或右键取消当前测量，点击 `×` 或再次按标尺快捷键退出。

测量基于单显示器屏幕快照，以物理像素为准，支持同步换算英寸、厘米、毫米和 DIP 单位。

### 文本提取器

单击文字可提取指针下的词，拖动框选可识别多行内容；拖动时按住 `Shift` 可平移选区，松开自动复制到剪贴板，按 `Esc` 取消。未识别到文字时不会覆盖原有剪贴板内容。

识别完全在本机通过已安装的 Windows OCR 语言包完成，支持常规（保留换行）、单行（合并为一行）和表格（按位置以制表符分列）三种捕获模式。

### 快捷键指南与冲突处理

快捷键指南支持停靠在屏幕左侧或右侧，并带有平滑的滑入/滑出过渡动画。长按 Windows 键默认显示任务栏编号指示器，也可改为打开快捷键指南、同时显示两者或排除特定应用。

在主页顶部进入**快捷方式冲突**即可查看内部及 Windows 系统快捷键冲突，支持重新录入、直达对应模块设置或忽略指定组合键。

## 设置、搜索与便携模式

- **全量设置搜索**：在标题栏搜索框即可按模块与子设置关键词检索，匹配项按对应模块/设置图标分类展示，支持键盘导航与「显示全部结果」详情页。
- **原生视觉体验**：自动跟随 Windows 深浅色主题、系统强调色、动效偏好与显示语言（简体中文 / 英文），切换实时生效并同步更新托盘菜单。
- **便携模式**：默认配置位于 `%APPDATA%\RustToys\config.toml`。在 `RustToys.exe` 同目录放置 `portable.flag` 或已有 `config.toml` 即可自动切换为本地便携配置（便携版 ZIP 已内置 `portable.flag`）。

## 编译与运行

环境要求：Windows 10 或 11（x64）、支持 Rust 2024 Edition 的稳定版工具链（`stable-x86_64-pc-windows-msvc`）、Visual Studio C++ 生成工具及包含 `rc.exe` 的 Windows SDK。

在仓库根目录执行：

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p rust-toys --bin RustToys
.\target\release\RustToys.exe
```

### 工作区结构

```text
crates/
├── core/                  # TOML 配置、颜色计算、快捷键、模块接口与事件
├── winapi-ext/            # Win32 API、全局快捷键、唤醒、鼠标钩子、Direct2D/DComp 覆盖层与 OCR
├── ui/                    # Slint Fluent 组件、窗口、主题、图标与多语言翻译
├── modules/
│   ├── always-on-top/     # 窗口置顶与圆角边框绘制
│   └── color-picker/      # 屏幕取色与像素放大镜
└── app/                   # 设置主窗口、搜索索引、托盘、屏幕标尺、快捷键指南与文本提取
```

### 发布与部署

推送与 `Cargo.toml` 版本号一致的标签（如 `v0.4.3`）即可触发[发布工作流](https://github.com/Aiubg/RustToys/blob/main/.github/workflows/release.yml)，自动完成格式校验、Clippy、单元测试、Windows x64 安装包与便携版构建及 `SHA256SUMS.txt` 发布。

静默安装时如需创建快捷方式，可传入对应安装程序参数：

| 安装程序 | 快捷方式参数 |
| --- | --- |
| [WiX 3.14.1 MSI](https://github.com/Aiubg/RustToys/blob/main/installer/build-msi.ps1) | `DESKTOPSHORTCUT=1 STARTMENUSHORTCUT=1` |
| [Inno Setup 6 EXE](https://github.com/Aiubg/RustToys/blob/main/installer/rusttoys.iss) | `/TASKS="desktopicon,startmenuicon"` |

## 许可证

[MIT 许可证](LICENSE)
