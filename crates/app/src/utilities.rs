//! Shared data for the dashboard and the tray. Only the dashboard navigates.
use super::{AppConfig, SharedAppState, sync_all_windows_appearance_and_state};
use Utility::*;
use rusttoys_ui::{Utility, UtilityEntry};
use slint::ModelRc;
use std::sync::Arc;

// The keys are independent of the page number (three switches share Mouse Utilities).
const ENGLISH: [Utility; 9] = [
    Awake,
    ColorPicker,
    FindMyMouse,
    Highlighter,
    Crosshairs,
    Ruler,
    ShortcutGuide,
    TextExtractor,
    WindowPinner,
];
const PINYIN: [Utility; 9] = [
    FindMyMouse,
    WindowPinner,
    ShortcutGuide,
    Ruler,
    Highlighter,
    Crosshairs,
    TextExtractor,
    Awake,
    ColorPicker,
];

fn enabled(cfg: &AppConfig, tool: Utility) -> bool {
    match tool {
        Awake => cfg.awake.enabled,
        ColorPicker => cfg.color_picker.enabled,
        FindMyMouse => cfg.mouse_utilities.find_my_mouse_enabled,
        Highlighter => cfg.mouse_utilities.highlighter_enabled,
        Crosshairs => cfg.mouse_utilities.crosshairs_enabled,
        Ruler => cfg.screen_ruler.enabled,
        ShortcutGuide => cfg.shortcut_guide.enabled,
        TextExtractor => cfg.text_extractor.enabled,
        WindowPinner => cfg.always_on_top.enabled,
    }
}

fn set_enabled(cfg: &mut AppConfig, tool: Utility, value: bool) {
    let flag = match tool {
        Awake => &mut cfg.awake.enabled,
        ColorPicker => &mut cfg.color_picker.enabled,
        FindMyMouse => &mut cfg.mouse_utilities.find_my_mouse_enabled,
        Highlighter => &mut cfg.mouse_utilities.highlighter_enabled,
        Crosshairs => &mut cfg.mouse_utilities.crosshairs_enabled,
        Ruler => &mut cfg.screen_ruler.enabled,
        ShortcutGuide => &mut cfg.shortcut_guide.enabled,
        TextExtractor => &mut cfg.text_extractor.enabled,
        WindowPinner => &mut cfg.always_on_top.enabled,
    };
    *flag = value;
}

pub fn toggle(state: &Arc<SharedAppState>, tool: Utility, value: bool) {
    let mut cfg = state.config.read().clone();
    set_enabled(&mut cfg, tool, value);
    state.save_and_apply(cfg);
    sync_all_windows_appearance_and_state(state);
}

fn ordered(cfg: &AppConfig, en: bool) -> [Utility; 9] {
    let mut order = if en { ENGLISH } else { PINYIN };
    if cfg.general.utilities_sort_by_status {
        order.sort_by_key(|&tool| !enabled(cfg, tool));
    }
    order
}

pub fn model(cfg: &AppConfig, en: bool) -> ModelRc<UtilityEntry> {
    let order = ordered(cfg, en);
    // Stable element identities allow the Slint rows to animate sorting in place.
    ModelRc::from(
        ENGLISH
            .map(|tool| UtilityEntry {
                tool,
                enabled: enabled(cfg, tool),
                rank: order.iter().position(|&item| item == tool).unwrap() as i32,
            })
            .as_slice(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_switches_and_stable_status_order() {
        let mut cfg = AppConfig::default();
        for tool in ENGLISH {
            set_enabled(&mut cfg, tool, false);
        }
        cfg.general.utilities_sort_by_status = true;
        for tool in ENGLISH {
            set_enabled(&mut cfg, tool, true);
            for en in [true, false] {
                let order = ordered(&cfg, en);
                assert_eq!(order[0], tool);
                assert!(order[1..].iter().all(|&other| !enabled(&cfg, other)));
            }
            set_enabled(&mut cfg, tool, false);
        }
        set_enabled(&mut cfg, Highlighter, true);
        set_enabled(&mut cfg, Awake, true);
        assert_eq!(ordered(&cfg, true)[..2], [Awake, Highlighter]);
        assert_eq!(ordered(&cfg, false)[..2], [Highlighter, Awake]);
        cfg.general.utilities_sort_by_status = false;
        assert_eq!(ordered(&cfg, true), ENGLISH);
        assert_eq!(ordered(&cfg, false), PINYIN);
    }
}
