# RustToys

[English](README.md) · **简体中文**

RustToys 是一套轻量的 Windows 桌面实用工具，灵感来自 [Microsoft PowerToys](https://github.com/microsoft/PowerToys)。它使用 Rust、Slint 和原生 Win32 API 开发。通过系统托盘，你可以快速置顶窗口、测量屏幕、选取颜色或查找鼠标指针。

## 下载与安装

[下载最新的 Windows x64 版本](https://github.com/Aiubg/RustToys/releases/latest)。下列三个版本任选其一即可。升级前，请先从系统托盘退出正在运行的 RustToys。

| 安装包 | 适用场景 |
| --- | --- |
| `RustToys-<tag>-x64-setup.exe` | 可选择仅为当前用户安装，或为电脑上的所有用户安装。 |
| `RustToys-<tag>-x64.msi` | 通过 Windows Installer 为电脑上的所有用户安装。 |
| `RustToys-<tag>-x64-portable.zip` | 完整解压后运行 `RustToys.exe`，设置保存在解压目录中。 |

两种安装程序均支持简体中文和英文。桌面快捷方式和开始菜单快捷方式可分别勾选，默认均不创建。每个版本都附带 `SHA256SUMS.txt`，可用于校验下载文件。

## 实用程序与默认快捷键

在**主页**中，使用开关启用工具，点击工具名称进入对应的设置页。系统托盘中的**所有程序**与主页共享开关状态和排序方式。快速访问和快捷方式列表只显示已启用的工具。

| 工具 | 默认快捷键 | 用途 |
| --- | --- | --- |
| 窗口置顶器 | `Win + Ctrl + T` | 置顶当前窗口，或取消置顶。 |
| 颜色选取器 | `Win + Shift + C` | 选取屏幕上的颜色并打开编辑器。 |
| 屏幕标尺 | `Win + Ctrl + Shift + M` | 测量选区尺寸或边缘之间的距离。 |
| 快捷键指南 | `Win + Shift + /` | 搜索和固定 Windows 及 RustToys 快捷键。 |
| 文本提取器 | `Win + Ctrl + Shift + T` | 框选屏幕区域，通过 Windows OCR 识别文字并复制到剪贴板。 |
| 查找我的鼠标 | 连按两次左侧 `Ctrl` | 用聚光灯突出显示指针。也可改用右侧 `Ctrl` 或晃动鼠标触发。 |
| 鼠标荧光笔 | `Win + Shift + H` | 开关聚光灯、渐隐圆点或扩散波纹效果。 |
| 鼠标指针十字准星 | `Win + Alt + P` | 显示或隐藏以鼠标指针为中心的十字准星。 |
| 唤醒 | 在设置中启用 | 在指定时长内或持续保持电脑唤醒，可同时保持屏幕常亮。 |

唤醒、鼠标荧光笔和鼠标指针十字准星默认关闭。三项鼠标工具均可独立启用。

### 窗口与鼠标工具

- **窗口置顶器**可使用 Windows 主题色或自定义边框颜色。你可以调整边框的不透明度、粗细和圆角，开启声音提示，或按进程名排除特定应用。
- **鼠标荧光笔**的波纹可跟随拖动，也可在松开鼠标右键时显示脉冲。**鼠标指针十字准星**支持调整颜色、尺寸和不透明度。

### 颜色选取器

取色时，滚动鼠标滚轮可放大像素。快捷键和快速访问共用同一项启动设置。你可以选择取色后打开编辑器、仅打开编辑器或仅复制颜色。

编辑器在取色点附近打开，显示五档明暗色阶和最近选取的颜色。单击即可复制 `HEX`、`RGB`、`HSL`、`HSV` 或 `CMYK` 格式的颜色值。

### 屏幕标尺

1. 从快速访问或通过快捷键打开标尺。使用浮动工具栏或 `Ctrl + 1` 至 `Ctrl + 4` 依次选择边界、间距、水平或垂直模式。
2. 拖动鼠标框选区域，或悬停以自动检测边缘。测量间距时，滚动滚轮可调节边缘检测容差，每次调整 15。
3. 单击或松开鼠标按键即可复制结果并返回工具栏。按住 `Shift` 可在屏幕上保留多次测量结果。
4. 按 `Esc` 或单击鼠标右键取消当前测量。点击 `×` 或再次按下标尺快捷键即可退出。

标尺基于屏幕快照测量，每次测量限于一台显示器，结果以物理像素为准。实际长度的换算取决于显示器报告的 DPI。设置中可选默认工具、按颜色通道检测边缘、线条颜色、端点标记及额外的度量单位。

### 文本提取器

单击文字可复制指针下的词，也可以在任一显示器上拖动鼠标框选多行文字。按住 `Shift` 可移动选区，松开鼠标后自动识别并复制，按 `Esc` 取消。如果没有识别到文字，可以重新框选，剪贴板内容保持不变。

识别在本机完成，默认优先匹配 Windows 显示语言对应的 OCR 语言包。可在设置中指定首选语言，也可在框选工具栏中临时切换。常规模式保留换行，单行模式合并多行，表格模式根据文字框的位置划分行列，用制表符分隔单元格。

### 快捷键指南与冲突处理

指南面板可停靠在屏幕左侧或右侧。默认情况下，长按 Windows 徽标键会显示任务栏应用编号。你也可以改为显示快捷键指南、同时显示两者，或在指定应用中禁用此手势。

滚动主页时，版本号和快捷方式冲突提示会保留在顶部。打开**快捷方式冲突**即可按组合键查看冲突、重新录入快捷键、跳转到工具设置页，或忽略指定组合键。录入 `Win + Shift + V` 等已被占用的组合键时，仍可在看到提示后保存，但 Windows 或其他应用可能会拦截该快捷键。

## 设置与便携模式

通过标题栏的搜索框可以快速查找设置。界面主题和语言默认跟随 Windows。你可以随时切换浅色或深色主题，也可以在简体中文和英文之间切换。语言更改会同步到托盘菜单，无需重启。

默认配置文件位于 `%APPDATA%\RustToys\config.toml`。如果 `RustToys.exe` 所在目录中有 `portable.flag` 或已有的 `config.toml`，程序会直接读写同目录下的 `config.toml`。便携版 ZIP 已包含 `portable.flag`。

## 编译与运行

使用 Windows 10 或 11（x64），安装支持 2024 版语言标准的 Rust 稳定版工具链（`stable-x86_64-pc-windows-msvc`）、Visual Studio C++ 生成工具，以及包含 `rc.exe` 的 Windows SDK。

在仓库根目录下运行以下命令。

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
├── winapi-ext/            # Win32 API、全局快捷键、唤醒、鼠标钩子与覆盖层
├── ui/                    # Slint 组件、窗口、主题与翻译
├── modules/
│   ├── always-on-top/     # 窗口置顶与边框绘制
│   └── color-picker/      # 屏幕取色与像素放大镜
└── app/                   # 设置、托盘、事件分发、屏幕标尺、快捷键指南与文本提取
```

### 发布与部署

推送与工作区版本号一致的标签（如 `v0.4.0`）即可触发[发布工作流](https://github.com/Aiubg/RustToys/blob/main/.github/workflows/release.yml)。GitHub Actions 会检查代码格式、运行 Clippy 和测试、构建 Windows x64 安装包与便携版，并将这些文件和校验清单一同发布到 GitHub Releases。

静默安装时，如需同时创建桌面和开始菜单快捷方式，请使用对应安装程序的参数。

| 安装程序 | 快捷方式参数 |
| --- | --- |
| [WiX 3.14.1 MSI](https://github.com/Aiubg/RustToys/blob/main/installer/build-msi.ps1) | `DESKTOPSHORTCUT=1 STARTMENUSHORTCUT=1` |
| [Inno Setup 6 EXE](https://github.com/Aiubg/RustToys/blob/main/installer/rusttoys.iss) | `/TASKS="desktopicon,startmenuicon"` |

## 许可证

[MIT 许可证](https://github.com/Aiubg/RustToys/blob/main/LICENSE)
