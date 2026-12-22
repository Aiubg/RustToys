use crate::{
    SharedAppState, module_hotkeys, module_name, slint_hwnd, sync_all_windows_appearance_and_state,
};
use parking_lot::Mutex;
use rusttoys_core::{AppConfig, HotkeySpec, Modifiers, ModuleId};
use rusttoys_ui::{ConflictsWindow, MainWindow};
use rusttoys_winapi::hotkey::{
    RecorderEvent, clear_recorder_held_mods, feed_recorder_scancode, probe_system_hotkey_conflict,
    start_hotkey_recording, stop_hotkey_recording,
};
use slint::winit_030::EventResult;
use slint::winit_030::winit::event::{ElementState, WindowEvent};
use slint::winit_030::winit::platform::scancode::PhysicalKeyExtScancode;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::sync::Arc;

#[derive(Default)]
struct DialogState {
    target: i32,
    candidate: Option<HotkeySpec>,
}

pub(crate) trait HotkeyDialogHost: ComponentHandle + 'static {
    fn dialog_open(&self) -> bool;
    fn set_dialog_open(&self, open: bool);
    fn set_dialog_keys(&self, keys: ModelRc<SharedString>);
    fn set_dialog_can_save(&self, can_save: bool);
    fn set_dialog_warning(&self, warning: SharedString);
    fn on_dialog_reset(&self, f: impl FnMut() + 'static);
    fn on_dialog_clear(&self, f: impl FnMut() + 'static);
    fn on_dialog_save(&self, f: impl FnMut() + 'static);
    fn on_dialog_cancel(&self, f: impl FnMut() + 'static);
}

macro_rules! impl_hotkey_dialog_host {
    ($ty:ty) => {
        impl HotkeyDialogHost for $ty {
            fn dialog_open(&self) -> bool {
                self.get_hotkey_dialog_open()
            }
            fn set_dialog_open(&self, open: bool) {
                self.set_hotkey_dialog_open(open);
            }
            fn set_dialog_keys(&self, keys: ModelRc<SharedString>) {
                self.set_hk_dialog_keys(keys);
            }
            fn set_dialog_can_save(&self, can_save: bool) {
                self.set_hk_dialog_can_save(can_save);
            }
            fn set_dialog_warning(&self, warning: SharedString) {
                self.set_hk_dialog_warning(warning);
            }
            fn on_dialog_reset(&self, f: impl FnMut() + 'static) {
                self.on_hotkey_dialog_reset(f);
            }
            fn on_dialog_clear(&self, f: impl FnMut() + 'static) {
                self.on_hotkey_dialog_clear(f);
            }
            fn on_dialog_save(&self, f: impl FnMut() + 'static) {
                self.on_hotkey_dialog_save(f);
            }
            fn on_dialog_cancel(&self, f: impl FnMut() + 'static) {
                self.on_hotkey_dialog_cancel(f);
            }
        }
    };
}

impl_hotkey_dialog_host!(MainWindow);
impl_hotkey_dialog_host!(ConflictsWindow);

pub(crate) fn hotkey_to_key_model(mods: Modifiers, vk: u32) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(hotkey_parts(mods, vk)))
}

pub(crate) fn hotkey_parts(mods: Modifiers, vk: u32) -> Vec<SharedString> {
    let mut parts: Vec<SharedString> = Vec::with_capacity(5);
    if mods.win {
        parts.push(SharedString::from("Win"));
    }
    if mods.ctrl {
        parts.push(SharedString::from("Ctrl"));
    }
    if mods.alt {
        parts.push(SharedString::from("Alt"));
    }
    if mods.shift {
        parts.push(SharedString::from("Shift"));
    }
    if vk != 0 {
        parts.push(SharedString::from(rusttoys_core::config::vk_to_name(vk)));
    }
    parts
}

fn current_hotkey(cfg: &AppConfig, target: i32) -> HotkeySpec {
    let (_, _, hotkey) = module_hotkeys(cfg)[target as usize];
    hotkey.clone()
}

fn set_hotkey(cfg: &mut AppConfig, target: i32, hk: HotkeySpec) {
    match module_hotkeys(cfg)[target as usize].0 {
        ModuleId::AlwaysOnTop => cfg.always_on_top.hotkey = hk,
        ModuleId::ColorPicker => cfg.color_picker.hotkey = hk,
        ModuleId::ScreenRuler => cfg.screen_ruler.hotkey = hk,
        ModuleId::ShortcutGuide => cfg.shortcut_guide.hotkey = hk,
        ModuleId::MouseHighlighter => cfg.mouse_utilities.highlighter_hotkey = hk,
        ModuleId::MouseCrosshairs => cfg.mouse_utilities.crosshairs_hotkey = hk,
        ModuleId::TextExtractor => cfg.text_extractor.hotkey = hk,
    }
}

fn default_hotkey(target: i32) -> HotkeySpec {
    current_hotkey(&AppConfig::default(), target)
}

fn evaluate_candidate(state: &SharedAppState, target: i32, spec: &HotkeySpec) -> (bool, String) {
    let en = state.resolve_english();
    if spec.modifiers.is_empty() {
        return (
            false,
            if en {
                "Shortcuts must start with the Windows key, Ctrl, Alt, or Shift."
            } else {
                "快捷方式应以 Windows 键、Ctrl、Alt 或 Shift 开头。"
            }
            .to_string(),
        );
    }

    let cfg = state.config.read();
    for (idx, (_, _, hk)) in module_hotkeys(&cfg).into_iter().enumerate() {
        if target != idx as i32 && hk == spec {
            let (en_name, zh_name) = module_name(idx as i32);
            return (
                true,
                if en {
                    format!("Shortcut conflict: {en_name} uses this combination.")
                } else {
                    format!("快捷键冲突：“{zh_name}”已使用此组合键。")
                },
            );
        }
    }
    drop(cfg);

    if let Some(conflict_msg) = probe_system_hotkey_conflict(spec, en) {
        return (true, conflict_msg.to_string());
    }
    (true, String::new())
}

pub(crate) fn handle_window_event(dialog_open: bool, ev: &WindowEvent) -> EventResult {
    if !dialog_open {
        return EventResult::Propagate;
    }
    match ev {
        WindowEvent::KeyboardInput {
            event,
            is_synthetic,
            ..
        } => {
            if !is_synthetic && let Some(scan) = event.physical_key.to_scancode() {
                feed_recorder_scancode(scan, event.state == ElementState::Pressed);
            }
            return EventResult::PreventDefault;
        }
        WindowEvent::Focused(false) => clear_recorder_held_mods(),
        _ => {}
    }
    EventResult::Propagate
}

/// Wires Reset / Clear / Save / Cancel callbacks and returns an `open(target)` handler.
pub(crate) fn install<H: HotkeyDialogHost>(
    win: &H,
    state: &Arc<SharedAppState>,
) -> impl Fn(i32) + 'static {
    let dlg_state = Arc::new(Mutex::new(DialogState::default()));

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        let ds = Arc::clone(&dlg_state);
        win.on_dialog_reset(move || {
            let Some(w) = weak.upgrade() else { return };
            let target = ds.lock().target;
            let def = default_hotkey(target);
            let (ok, warn) = evaluate_candidate(&st, target, &def);
            ds.lock().candidate = Some(def.clone());
            w.set_dialog_keys(hotkey_to_key_model(def.modifiers, def.vk));
            w.set_dialog_can_save(ok);
            w.set_dialog_warning(SharedString::from(warn));
        });
    }

    {
        let weak = win.as_weak();
        let ds = Arc::clone(&dlg_state);
        win.on_dialog_clear(move || {
            let Some(w) = weak.upgrade() else { return };
            ds.lock().candidate = None;
            w.set_dialog_keys(ModelRc::new(VecModel::<SharedString>::default()));
            w.set_dialog_can_save(false);
            w.set_dialog_warning(SharedString::default());
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        let ds = Arc::clone(&dlg_state);
        win.on_dialog_save(move || {
            stop_hotkey_recording();
            let Some(w) = weak.upgrade() else {
                st.sync_hotkeys();
                return;
            };
            let (target, cand) = {
                let g = ds.lock();
                (g.target, g.candidate.clone())
            };
            let mut cfg = st.config.read().clone();
            if let Some(hk) = cand
                && hk != current_hotkey(&cfg, target)
            {
                set_hotkey(&mut cfg, target, hk);
                st.save_and_apply(cfg);
                sync_all_windows_appearance_and_state(&st);
            } else {
                st.sync_hotkeys();
            }
            w.set_dialog_open(false);
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_dialog_cancel(move || {
            stop_hotkey_recording();
            if let Some(w) = weak.upgrade() {
                w.set_dialog_open(false);
            }
            st.sync_hotkeys();
        });
    }

    let st = Arc::clone(state);
    let weak = win.as_weak();
    move |target| {
        let Some(w) = weak.upgrade() else { return };
        // Pause this app's own hotkeys before probing so self-registration never false-positives.
        st.hotkeys.update_hotkeys_sync(Vec::new());

        let current = current_hotkey(&st.config.read(), target);
        let (can_save, warning) = evaluate_candidate(&st, target, &current);
        {
            let mut g = dlg_state.lock();
            g.target = target;
            g.candidate = Some(current.clone());
        }

        w.set_dialog_keys(hotkey_to_key_model(current.modifiers, current.vk));
        w.set_dialog_can_save(can_save);
        w.set_dialog_warning(SharedString::from(warning));
        w.set_dialog_open(true);

        let state = Arc::clone(&st);
        let dialog = Arc::clone(&dlg_state);
        let weak = w.as_weak();
        start_hotkey_recording(slint_hwnd(w.window()), move |event| {
            let state = Arc::clone(&state);
            let dialog = Arc::clone(&dialog);
            let weak = weak.clone();
            if let Err(error) = slint::invoke_from_event_loop(move || {
                let Some(w) = weak.upgrade() else { return };
                if !w.dialog_open() || dialog.lock().target != target {
                    return;
                }
                match event {
                    RecorderEvent::Cancel => {
                        stop_hotkey_recording();
                        w.set_dialog_open(false);
                        state.sync_hotkeys();
                    }
                    RecorderEvent::Chord { modifiers, vk } => {
                        w.set_dialog_keys(hotkey_to_key_model(modifiers, vk));
                        let spec = HotkeySpec::new(modifiers, vk);
                        let (ok, warning) = if vk == 0 {
                            (false, String::new())
                        } else {
                            evaluate_candidate(&state, target, &spec)
                        };
                        dialog.lock().candidate = ok.then_some(spec);
                        w.set_dialog_can_save(ok);
                        w.set_dialog_warning(warning.into());
                    }
                }
            }) {
                rusttoys_winapi::trace_error("dispatch shortcut input", error);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorder_targets_match_registered_shortcuts() {
        let mut cfg = AppConfig::default();
        for target in 0..module_hotkeys(&cfg).len() as i32 {
            let default = default_hotkey(target);
            assert_eq!(current_hotkey(&cfg, target), default);
            let mut custom = default.clone();
            custom.vk = 0x56;
            set_hotkey(&mut cfg, target, custom.clone());
            assert_eq!(current_hotkey(&cfg, target), custom);
            set_hotkey(&mut cfg, target, default.clone());
            assert_eq!(current_hotkey(&cfg, target), default);
        }
    }
}
