use rusttoys_ui::SearchHit;
use slint::{ModelRc, SharedString, VecModel};

/// Maximum number of suggestions shown directly inside the dropdown flyout.
pub const DROPDOWN_LIMIT: usize = 5;

#[derive(Clone, Copy)]
enum EntryIcon {
    Module(i32),
    Glyph(&'static str),
}

// Module PNG icon IDs matching `ModuleIcon` in `crates/ui/ui/icons.slint`.
const ICON_AOT: EntryIcon = EntryIcon::Module(1);
const ICON_CP: EntryIcon = EntryIcon::Module(2);
const ICON_RULER: EntryIcon = EntryIcon::Module(3);
const ICON_SG: EntryIcon = EntryIcon::Module(4);
const ICON_AWAKE: EntryIcon = EntryIcon::Module(5);
const ICON_OCR: EntryIcon = EntryIcon::Module(6);
const ICON_MOUSE: EntryIcon = EntryIcon::Module(7);
const ICON_FMM: EntryIcon = EntryIcon::Module(8);
const ICON_HL: EntryIcon = EntryIcon::Module(9);
const ICON_CH: EntryIcon = EntryIcon::Module(10);

// Segoe Fluent Icons code points matching `Glyphs` in `crates/ui/ui/icons.slint`.
const G_HOME: EntryIcon = EntryIcon::Glyph("\u{e80f}");
const G_SETTINGS: EntryIcon = EntryIcon::Glyph("\u{e713}");
const G_SHORTCUT: EntryIcon = EntryIcon::Glyph("\u{eda7}");
const G_KEYBOARD: EntryIcon = EntryIcon::Glyph("\u{e765}");
const G_DOCK: EntryIcon = EntryIcon::Glyph("\u{e8a0}");
const G_COLOR: EntryIcon = EntryIcon::Glyph("\u{e790}");
const G_STARTUP: EntryIcon = EntryIcon::Glyph("\u{f71c}");
const G_TRAY: EntryIcon = EntryIcon::Glyph("\u{e75b}");
const G_LANGUAGE: EntryIcon = EntryIcon::Glyph("\u{f2b7}");
const G_VOLUME: EntryIcon = EntryIcon::Glyph("\u{e7f3}");
const G_BORDER: EntryIcon = EntryIcon::Glyph("\u{eb3c}");
const G_BLOCKED: EntryIcon = EntryIcon::Glyph("\u{ece4}");
const G_ACTIVATION: EntryIcon = EntryIcon::Glyph("\u{ec4e}");
const G_CLIPBOARD: EntryIcon = EntryIcon::Glyph("\u{f0e3}");
const G_CHANNEL: EntryIcon = EntryIcon::Glyph("\u{e7fb}");
const G_LIGHTNING: EntryIcon = EntryIcon::Glyph("\u{e945}");
const G_BOUNDS: EntryIcon = EntryIcon::Glyph("\u{ef20}");
const G_RULER: EntryIcon = EntryIcon::Glyph("\u{ecc6}");
const G_CLOCK: EntryIcon = EntryIcon::Glyph("\u{e916}");
const G_MOUSE: EntryIcon = EntryIcon::Glyph("\u{e961}");
const G_SCREEN: EntryIcon = EntryIcon::Glyph("\u{e7f4}");

struct SearchEntry {
    zh_title: &'static str,
    en_title: &'static str,
    zh_sub: &'static str,
    en_sub: &'static str,
    keywords: &'static str,
    page: i32,
    section: i32,
    icon: EntryIcon,
}

macro_rules! entry {
    ($zt:expr, $et:expr, $zs:expr, $es:expr, $kw:expr, $page:expr, $sec:expr, $icon:expr) => {
        SearchEntry {
            zh_title: $zt,
            en_title: $et,
            zh_sub: $zs,
            en_sub: $es,
            keywords: $kw,
            page: $page,
            section: $sec,
            icon: $icon,
        }
    };
}

// target-page: -1 = Conflicts dialog, 0 = Home, 1 = General, 2 = Window Pinner,
// 3 = Color Picker, 4 = Screen Ruler, 5 = Shortcut Guide, 6 = Awake,
// 7 = Text Extractor, 8 = Mouse Utilities.
#[rustfmt::skip]
const INDEX: &[SearchEntry] = &[
    // Home & Conflicts
    entry!("主页", "Home", "", "", "home dashboard 主页 仪表板 快速访问 实用程序", 0, 0, G_HOME),
    entry!("快捷方式冲突", "Shortcut conflicts", "主页", "Home", "conflict hotkey shortcut 冲突 快捷键", -1, 0, G_SHORTCUT),

    // General (page 1)
    entry!("常规", "General", "", "", "general settings 常规 设置", 1, 0, G_SETTINGS),
    entry!("开机自启动", "Run at startup", "常规", "General", "startup boot autostart 开机 自启 启动", 1, 0, G_STARTUP),
    entry!("启动时最小化到系统托盘", "Start minimized to system tray", "常规", "General", "tray minimized background 托盘 最小化 后台", 1, 0, G_TRAY),
    entry!("语言", "Language", "常规", "General", "language locale i18n chinese english 语言 中文 英文", 1, 0, G_LANGUAGE),
    entry!("主题", "Theme", "常规", "General", "theme dark light appearance color 主题 深色 浅色 外观 颜色", 1, 0, G_COLOR),

    // Window Pinner / Always on Top (page 2)
    entry!("窗口置顶器", "Window Pinner", "", "", "always on top window pinner pin 置顶 固定 窗口置顶器", 2, 0, ICON_AOT),
    entry!("启用窗口置顶器", "Enable Window Pinner", "窗口置顶器", "Window Pinner", "enable always on top 启用 置顶", 2, 0, ICON_AOT),
    entry!("激活快捷键", "Activation shortcut", "窗口置顶器", "Window Pinner", "hotkey shortcut win ctrl t 快捷键 置顶", 2, 0, G_SHORTCUT),
    entry!("让已置顶的窗口周围显示边框", "Show a border around the pinned window", "窗口置顶器", "Window Pinner", "border frame 边框 置顶", 2, 1, G_BORDER),
    entry!("颜色模式", "Color mode", "窗口置顶器", "Window Pinner", "border color mode custom accent 边框 颜色模式 自定义", 2, 1, G_COLOR),
    entry!("边框颜色", "Border color", "窗口置顶器", "Window Pinner", "border color 边框 颜色", 2, 1, G_COLOR),
    entry!("不透明度(%)", "Opacity (%)", "窗口置顶器", "Window Pinner", "border opacity 边框 不透明度 透明度", 2, 1, G_BORDER),
    entry!("粗细(px)", "Thickness (px)", "窗口置顶器", "Window Pinner", "border thickness width 边框 粗细 宽度", 2, 1, G_BORDER),
    entry!("启用圆角", "Rounded corners", "窗口置顶器", "Window Pinner", "rounded corners border 圆角 边框", 2, 1, G_BORDER),
    entry!("固定窗口时播放声音", "Play a sound when pinning a window", "窗口置顶器", "Window Pinner", "sound audio beep 声音 音效 提示音", 2, 0, G_VOLUME),
    entry!("排除的应用", "Excluded apps", "窗口置顶器", "Window Pinner", "excluded apps ignore process outlook 排除 忽略 进程", 2, 2, G_BLOCKED),

    // Color Picker (page 3)
    entry!("颜色选取器", "Color Picker", "", "", "color picker eyedropper 取色 吸管 颜色选取器", 3, 0, ICON_CP),
    entry!("启用颜色选取器", "Enable Color Picker", "颜色选取器", "Color Picker", "enable color picker 启用 取色 颜色", 3, 0, ICON_CP),
    entry!("激活快捷键", "Activation shortcut", "颜色选取器", "Color Picker", "hotkey shortcut win shift c 快捷键 取色", 3, 0, G_SHORTCUT),
    entry!("激活行为", "Activation behavior", "颜色选取器", "Color Picker", "activation behavior editor pick 激活 行为 编辑器", 3, 0, G_ACTIVATION),
    entry!("默认颜色格式", "Default color format", "颜色选取器", "Color Picker", "default format clipboard hex rgb hsl hsv cmyk 默认 颜色 格式 剪贴板", 3, 0, G_CLIPBOARD),
    entry!("颜色格式", "Color formats", "颜色选取器", "Color Picker", "hex rgb hsl hsv cmyk format 颜色 格式", 3, 0, G_COLOR),

    // Screen Ruler (page 4)
    entry!("屏幕标尺", "Screen Ruler", "", "", "screen ruler measure pixels 屏幕标尺 测量 像素 距离", 4, 0, ICON_RULER),
    entry!("启用屏幕标尺", "Enable Screen Ruler", "屏幕标尺", "Screen Ruler", "enable screen ruler 启用 屏幕标尺", 4, 0, ICON_RULER),
    entry!("激活快捷键", "Activation shortcut", "屏幕标尺", "Screen Ruler", "hotkey shortcut ruler 快捷键 标尺", 4, 0, G_SHORTCUT),
    entry!("默认模式", "Default mode", "屏幕标尺", "Screen Ruler", "default mode bounds spacing horizontal vertical 默认 模式 边界 间距 水平 垂直", 4, 0, G_BOUNDS),
    entry!("按颜色通道检测边缘", "Detect edges per color channel", "屏幕标尺", "Screen Ruler", "edge detection channel color 边缘检测 颜色 通道", 4, 0, G_CHANNEL),
    entry!("额外度量单位", "Additional unit", "屏幕标尺", "Screen Ruler", "unit pixels inches cm mm dip 单位 像素 英寸 厘米 毫米", 4, 0, G_RULER),
    entry!("在测量线两端绘制脚标记", "Draw feet on measurement lines", "屏幕标尺", "Screen Ruler", "feet lines draw 测量线 脚标记", 4, 0, G_RULER),
    entry!("线条颜色", "Line color", "屏幕标尺", "Screen Ruler", "line color 线条 颜色", 4, 0, G_COLOR),

    // Shortcut Guide (page 5)
    entry!("快捷键指南", "Shortcut Guide", "", "", "shortcut guide shortcuts overlay 快捷键指南 快捷方式", 5, 0, ICON_SG),
    entry!("启用快捷键指南", "Enable Shortcut Guide", "快捷键指南", "Shortcut Guide", "enable shortcut guide 启用 快捷键指南", 5, 0, ICON_SG),
    entry!("激活快捷键", "Activation shortcut", "快捷键指南", "Shortcut Guide", "hotkey shortcut win shift / 快捷键 快捷方式", 5, 0, G_SHORTCUT),
    entry!("按住 Windows 徽标键", "Press and hold Windows key", "快捷键指南", "Shortcut Guide", "hold win key taskbar indicators 长按 任务栏 指示器", 5, 1, G_KEYBOARD),
    entry!("按住时长 (毫秒)", "Press duration (ms)", "快捷键指南", "Shortcut Guide", "hold duration ms delay 按住时长 毫秒 延迟", 5, 1, G_CLOCK),
    entry!("窗口位置", "Window position", "快捷键指南", "Shortcut Guide", "window position dock left right 窗口位置 左侧 右侧", 5, 0, G_DOCK),
    entry!("排除的应用", "Excluded apps", "快捷键指南", "Shortcut Guide", "excluded apps ignore process 排除 忽略 进程", 5, 2, G_BLOCKED),

    // Awake (page 6)
    entry!("唤醒", "Awake", "", "", "awake keep awake sleep 唤醒 保持唤醒 防止睡眠", 6, 0, ICON_AWAKE),
    entry!("启用唤醒", "Enable Awake", "唤醒", "Awake", "enable awake 启用 唤醒", 6, 0, ICON_AWAKE),
    entry!("模式", "Mode", "唤醒", "Awake", "awake mode passive indefinite timed 模式 被动 无限期 限时 定时", 6, 0, G_LIGHTNING),
    entry!("保持屏幕常亮", "Keep screen on", "唤醒", "Awake", "keep screen on display 屏幕 常亮 息屏", 6, 0, G_SCREEN),
    entry!("限时时长", "Timed duration", "唤醒", "Awake", "hours minutes timer timed 小时 分钟 定时", 6, 0, G_CLOCK),

    // Text Extractor (page 7)
    entry!("文本提取器", "Text Extractor", "", "", "text extractor ocr screen copy 文本提取器 文字 识别 截图 复制", 7, 0, ICON_OCR),
    entry!("启用文本提取器", "Enable Text Extractor", "文本提取器", "Text Extractor", "enable text extractor ocr 启用 文本提取器 文字", 7, 0, ICON_OCR),
    entry!("激活快捷键", "Activation shortcut", "文本提取器", "Text Extractor", "hotkey shortcut ocr text 快捷键 文本 文字", 7, 0, G_SHORTCUT),
    entry!("首选语言", "Preferred language", "文本提取器", "Text Extractor", "ocr language pack preferred 首选语言 语言包 文本", 7, 0, G_LANGUAGE),
    entry!("默认捕获模式", "Default capture mode", "文本提取器", "Text Extractor", "capture mode normal single line table 捕获 模式 常规 单行 表格 文本", 7, 0, G_SETTINGS),

    // Mouse Utilities (page 8)
    entry!("鼠标实用工具", "Mouse Utilities", "", "", "mouse utilities pointer cursor 鼠标实用工具 鼠标 指针 光标", 8, 0, ICON_MOUSE),

    // Find My Mouse (page 8, section 1)
    entry!("查找我的鼠标", "Find My Mouse", "鼠标实用工具", "Mouse Utilities", "find my mouse spotlight shake ctrl 查找我的鼠标 定位 聚光灯 晃动", 8, 1, ICON_FMM),
    entry!("启用查找我的鼠标", "Enable Find My Mouse", "查找我的鼠标", "Find My Mouse", "enable find my mouse 启用 查找我的鼠标", 8, 1, ICON_FMM),
    entry!("激活方式", "Activation method", "查找我的鼠标", "Find My Mouse", "activation left right ctrl shake 激活方式 晃动鼠标", 8, 1, G_MOUSE),
    entry!("聚光灯半径 (像素)", "Spotlight radius (px)", "查找我的鼠标", "Find My Mouse", "spotlight radius size 聚光灯 半径 大小", 8, 11, G_BORDER),
    entry!("遮罩不透明度 (%)", "Overlay opacity (%)", "查找我的鼠标", "Find My Mouse", "overlay opacity 遮罩 不透明度", 8, 11, G_BORDER),
    entry!("背景色", "Background color", "查找我的鼠标", "Find My Mouse", "background color 背景色 颜色", 8, 11, G_COLOR),
    entry!("聚光灯颜色", "Spotlight color", "查找我的鼠标", "Find My Mouse", "spotlight color 聚光灯 颜色", 8, 11, G_COLOR),
    entry!("排除的应用", "Excluded apps", "查找我的鼠标", "Find My Mouse", "excluded apps ignore process 排除 忽略 进程", 8, 11, G_BLOCKED),

    // Mouse Highlighter (page 8, section 2)
    entry!("鼠标荧光笔", "Mouse Highlighter", "鼠标实用工具", "Mouse Utilities", "mouse highlighter click ripple 鼠标荧光笔 点击 高亮 波纹", 8, 2, ICON_HL),
    entry!("启用鼠标荧光笔", "Enable Mouse Highlighter", "鼠标荧光笔", "Mouse Highlighter", "enable mouse highlighter 启用 鼠标荧光笔", 8, 2, ICON_HL),
    entry!("激活快捷键", "Activation shortcut", "鼠标荧光笔", "Mouse Highlighter", "hotkey shortcut highlighter 快捷键 荧光笔", 8, 2, G_SHORTCUT),
    entry!("突出显示模式", "Highlight mode", "鼠标荧光笔", "Mouse Highlighter", "highlight mode spotlight circle ripple 突出显示 模式 聚光灯 圆形 波纹", 8, 12, G_COLOR),
    entry!("主要按钮突出显示颜色", "Primary button highlight color", "鼠标荧光笔", "Mouse Highlighter", "left primary button color 左键 主要按钮 颜色", 8, 12, G_COLOR),
    entry!("辅助按钮突出显示颜色", "Secondary button highlight color", "鼠标荧光笔", "Mouse Highlighter", "right secondary button color 右键 辅助按钮 颜色", 8, 12, G_COLOR),
    entry!("半径 (像素)", "Radius (px)", "鼠标荧光笔", "Mouse Highlighter", "highlighter radius size 荧光笔 半径", 8, 12, G_SETTINGS),
    entry!("淡出延迟 (毫秒)", "Fade delay (ms)", "鼠标荧光笔", "Mouse Highlighter", "fade delay ms 淡出 延迟", 8, 12, G_CLOCK),
    entry!("淡化持续时间 (毫秒)", "Fade duration (ms)", "鼠标荧光笔", "Mouse Highlighter", "fade duration ms 淡化 持续时间", 8, 12, G_CLOCK),
    entry!("波纹大小 (像素)", "Ripple size (px)", "鼠标荧光笔", "Mouse Highlighter", "ripple size 波纹 大小", 8, 12, G_SETTINGS),
    entry!("波纹强度 (%)", "Ripple intensity (%)", "鼠标荧光笔", "Mouse Highlighter", "ripple intensity 波纹 强度", 8, 12, G_SETTINGS),
    entry!("波纹持续时间 (毫秒)", "Ripple duration (ms)", "鼠标荧光笔", "Mouse Highlighter", "ripple duration 波纹 持续时间", 8, 12, G_CLOCK),

    // Mouse Pointer Crosshairs (page 8, section 3)
    entry!("鼠标指针十字准星", "Mouse Pointer Crosshairs", "鼠标实用工具", "Mouse Utilities", "mouse pointer crosshairs 鼠标指针十字准星 十字线 光标", 8, 3, ICON_CH),
    entry!("启用鼠标指针十字准星", "Enable Mouse Pointer Crosshairs", "鼠标指针十字准星", "Mouse Pointer Crosshairs", "enable crosshairs 启用 十字准星", 8, 3, ICON_CH),
    entry!("激活快捷键", "Activation shortcut", "鼠标指针十字准星", "Mouse Pointer Crosshairs", "hotkey shortcut crosshairs 快捷键 十字准星", 8, 3, G_SHORTCUT),
    entry!("准星颜色", "Crosshair color", "鼠标指针十字准星", "Mouse Pointer Crosshairs", "crosshair color 准星 颜色", 8, 13, G_COLOR),
    entry!("边框颜色", "Border color", "鼠标指针十字准星", "Mouse Pointer Crosshairs", "crosshair border color 边框 颜色", 8, 13, G_COLOR),
    entry!("中心半径 (像素)", "Center radius (px)", "鼠标指针十字准星", "Mouse Pointer Crosshairs", "center radius 中心半径 半径", 8, 13, G_BORDER),
];

fn match_rank(entry: &SearchEntry, q: &str, is_en: bool) -> Option<u8> {
    let (primary, alt) = if is_en {
        (entry.en_title, entry.zh_title)
    } else {
        (entry.zh_title, entry.en_title)
    };
    let primary_l = primary.to_ascii_lowercase();
    let alt_l = alt.to_ascii_lowercase();
    let sub_zh = entry.zh_sub.to_ascii_lowercase();
    let sub_en = entry.en_sub.to_ascii_lowercase();

    if primary_l == q || alt_l == q {
        Some(if entry.zh_sub.is_empty() { 0 } else { 1 })
    } else if primary_l.starts_with(q) || alt_l.starts_with(q) {
        Some(if entry.zh_sub.is_empty() { 2 } else { 3 })
    } else if primary_l.contains(q) || alt_l.contains(q) {
        Some(if entry.zh_sub.is_empty() { 4 } else { 5 })
    } else if sub_zh.contains(q) || sub_en.contains(q) {
        Some(6)
    } else if entry.keywords.contains(q) {
        Some(7)
    } else {
        None
    }
}

fn to_hit(entry: &SearchEntry, is_en: bool) -> SearchHit {
    let (icon_kind, glyph) = match entry.icon {
        EntryIcon::Module(id) => (id, ""),
        EntryIcon::Glyph(g) => (0, g),
    };
    SearchHit {
        title: SharedString::from(if is_en {
            entry.en_title
        } else {
            entry.zh_title
        }),
        subtitle: SharedString::from(if is_en { entry.en_sub } else { entry.zh_sub }),
        target_page: entry.page,
        section: entry.section,
        icon_kind,
        glyph: SharedString::from(glyph),
    }
}

pub struct SearchOutcome {
    pub dropdown: ModelRc<SearchHit>,
    pub all: ModelRc<SearchHit>,
}

pub fn search_settings(query: &str, is_en: bool) -> SearchOutcome {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return SearchOutcome {
            dropdown: ModelRc::new(VecModel::<SearchHit>::default()),
            all: ModelRc::new(VecModel::<SearchHit>::default()),
        };
    }

    let mut ranked: Vec<(u8, usize, &SearchEntry)> = INDEX
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match_rank(e, &q, is_en).map(|r| (r, i, e)))
        .collect();
    ranked.sort_by_key(|&(rank, idx, _)| (rank, idx));

    let all_hits: Vec<SearchHit> = ranked.iter().map(|(_, _, e)| to_hit(e, is_en)).collect();
    let dropdown_hits: Vec<SearchHit> = all_hits.iter().take(DROPDOWN_LIMIT).cloned().collect();

    SearchOutcome {
        dropdown: ModelRc::new(VecModel::from(dropdown_hits)),
        all: ModelRc::new(VecModel::from(all_hits)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    #[test]
    fn ranks_module_and_subsettings_with_distinct_icons() {
        let out = search_settings("文本", false);
        assert!(out.all.row_count() >= 4);
        assert_eq!(
            out.dropdown.row_count(),
            out.all.row_count().min(DROPDOWN_LIMIT)
        );
        let first = out.dropdown.row_data(0).unwrap();
        assert_eq!(first.title, "文本提取器");
        assert_eq!(first.subtitle, "");
        assert_eq!(first.icon_kind, 6);

        let all_sub: Vec<_> = (0..out.all.row_count())
            .map(|i| out.all.row_data(i).unwrap())
            .collect();
        assert!(
            all_sub
                .iter()
                .any(|h| h.title == "首选语言" && h.icon_kind == 0 && !h.glyph.is_empty())
        );
        assert!(
            all_sub
                .iter()
                .any(|h| h.title == "默认捕获模式" && h.subtitle == "文本提取器")
        );
    }

    #[test]
    fn color_query_returns_more_than_dropdown_limit_for_show_all() {
        let out = search_settings("颜色", false);
        assert!(out.all.row_count() > DROPDOWN_LIMIT);
        assert_eq!(out.dropdown.row_count(), DROPDOWN_LIMIT);
    }

    #[test]
    fn empty_query_returns_no_results() {
        let out = search_settings("   ", true);
        assert_eq!(out.dropdown.row_count(), 0);
        assert_eq!(out.all.row_count(), 0);
    }
}
