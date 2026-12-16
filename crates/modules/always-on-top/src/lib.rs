mod border;

use border::{BorderManager, BorderStyle};
use parking_lot::RwLock;
use rusttoys_core::{
    AlwaysOnTopSettings, AppConfig, HotkeySpec, ModuleId, ModuleMeta, PowerModule,
};
use rusttoys_winapi::sound::play_pin_sound;
use rusttoys_winapi::theme::system_accent_color;
use rusttoys_winapi::window::{
    get_foreground_window, get_window_process_name, is_system_shell_window, is_window_topmost,
    is_window_valid,
};

pub struct AlwaysOnTopModule {
    settings: RwLock<AlwaysOnTopSettings>,
    border_manager: BorderManager,
}

impl AlwaysOnTopModule {
    pub fn new(initial: AlwaysOnTopSettings) -> Self {
        let style = Self::build_style(&initial);
        let border_manager = BorderManager::start(style);
        Self {
            settings: RwLock::new(initial),
            border_manager,
        }
    }

    fn build_style(s: &AlwaysOnTopSettings) -> BorderStyle {
        let color = if s.use_system_accent_color {
            system_accent_color()
        } else {
            s.border_color
        };
        BorderStyle {
            show_border: s.show_border,
            color,
            opacity: s.border_opacity,
            thickness: s.border_thickness,
            round_corners: s.round_corners,
        }
    }

    pub fn unpin_all(&self) {
        self.border_manager.unpin_all();
    }

    pub fn toggle_foreground(&self) {
        let cfg = self.settings.read().clone();
        if !cfg.enabled {
            return;
        }
        let Some(hwnd) = get_foreground_window() else {
            return;
        };
        if !is_window_valid(hwnd) || is_system_shell_window(hwnd) {
            return;
        }

        // Check excluded applications list (case-insensitive)
        if let Some(proc_name) = get_window_process_name(hwnd) {
            let lower = proc_name.to_ascii_lowercase();
            if cfg
                .excluded_apps
                .iter()
                .any(|e| e.trim().eq_ignore_ascii_case(&lower))
            {
                return;
            }
        }

        let already_pinned = self.border_manager.is_pinned(hwnd) || is_window_topmost(hwnd);
        if already_pinned {
            self.border_manager.unpin(hwnd);
            if cfg.play_sound {
                play_pin_sound(false);
            }
        } else {
            self.border_manager.pin(hwnd);
            if cfg.play_sound {
                play_pin_sound(true);
            }
        }
    }
}

impl PowerModule for AlwaysOnTopModule {
    fn id(&self) -> ModuleId {
        ModuleId::AlwaysOnTop
    }

    fn meta(&self) -> ModuleMeta {
        ModuleMeta {
            id: ModuleId::AlwaysOnTop,
            name: "窗口置顶器",
            short_desc: "使用快捷键将任意窗口置顶，并附加高亮圆角边框与实时跟随",
            category: "窗口管理",
        }
    }

    fn is_enabled(&self) -> bool {
        self.settings.read().enabled
    }

    fn hotkey(&self) -> Option<HotkeySpec> {
        Some(self.settings.read().hotkey.clone())
    }

    fn apply_config(&self, config: &AppConfig) {
        let new_cfg = config.always_on_top.clone();
        let was_enabled = self.settings.read().enabled;
        *self.settings.write() = new_cfg.clone();

        if !new_cfg.enabled && was_enabled {
            self.border_manager.unpin_all();
        } else {
            self.border_manager
                .update_style(Self::build_style(&new_cfg));
        }
    }

    fn on_hotkey(&self) {
        self.toggle_foreground();
    }

    fn shutdown(&self) {
        self.border_manager.unpin_all();
        self.border_manager.shutdown();
    }
}
