mod overlay;

use crossbeam_channel::Sender;
use overlay::{PickOutcome, start_pick_session};
use parking_lot::RwLock;
use rusttoys_core::{
    AppConfig, AppEvent, ColorPickerActivation, ColorPickerSettings, HotkeySpec, ModuleId,
    ModuleMeta, PowerModule, RgbColor,
};
use rusttoys_winapi::clipboard::copy_text_to_clipboard;

pub struct ColorPickerModule {
    settings: RwLock<ColorPickerSettings>,
    event_tx: Sender<AppEvent>,
}

impl ColorPickerModule {
    pub fn new(initial: ColorPickerSettings, event_tx: Sender<AppEvent>) -> Self {
        Self {
            settings: RwLock::new(initial),
            event_tx,
        }
    }

    pub fn trigger(&self, force_pick: bool) {
        let cfg = self.settings.read().clone();
        if !cfg.enabled && !force_pick {
            return;
        }

        if !force_pick && cfg.activation_behavior == ColorPickerActivation::OpenEditorOnly {
            let color = cfg
                .color_history
                .first()
                .copied()
                .unwrap_or(RgbColor::new(0, 120, 212));
            let pos = match rusttoys_winapi::screen::get_cursor_pos() {
                Ok(pos) => pos,
                Err(error) => return rusttoys_winapi::show_error(error),
            };
            let _ = self.event_tx.send(AppEvent::OpenColorEditor {
                color,
                cursor_pos: Some(pos),
            });
            return;
        }

        let open_editor =
            force_pick || cfg.activation_behavior == ColorPickerActivation::PickAndOpenEditor;
        let default_format = cfg.default_format;
        let tx = self.event_tx.clone();

        start_pick_session(default_format, open_editor, move |outcome| {
            if let PickOutcome::Picked {
                color,
                open_editor,
                cursor_pos,
            } = outcome
            {
                let formatted = default_format.format(color);
                if let Err(error) = copy_text_to_clipboard(&formatted) {
                    rusttoys_winapi::show_error(error);
                }
                if open_editor {
                    let _ = tx.send(AppEvent::OpenColorEditor {
                        color,
                        cursor_pos: Some(cursor_pos),
                    });
                }
            }
        });
    }
}

impl PowerModule for ColorPickerModule {
    fn id(&self) -> ModuleId {
        ModuleId::ColorPicker
    }

    fn meta(&self) -> ModuleMeta {
        ModuleMeta {
            id: ModuleId::ColorPicker,
            name: "Color Picker",
            short_desc: "系统级屏幕放大镜取色器，支持滚轮缩放、多格式转换与历史色板编辑器",
            category: "设计与开发",
        }
    }

    fn is_enabled(&self) -> bool {
        self.settings.read().enabled
    }

    fn hotkey(&self) -> Option<HotkeySpec> {
        Some(self.settings.read().hotkey.clone())
    }

    fn apply_config(&self, config: &AppConfig) {
        *self.settings.write() = config.color_picker.clone();
    }

    fn on_hotkey(&self) {
        self.trigger(false);
    }

    fn shutdown(&self) {}
}
