use crate::config::{AppConfig, HotkeySpec};
use crate::events::ModuleId;

#[derive(Debug, Clone)]
pub struct ModuleMeta {
    pub id: ModuleId,
    pub name: &'static str,
    pub short_desc: &'static str,
    pub category: &'static str,
}

/// Extensible plugin trait for every RustToys utility.
/// Adding a future tool (e.g. Awake, Launcher, FancyZones) only requires
/// implementing `PowerModule` and registering it in `ModuleRegistry`.
pub trait PowerModule: Send + Sync {
    fn id(&self) -> ModuleId;
    fn meta(&self) -> ModuleMeta;
    fn is_enabled(&self) -> bool;
    fn hotkey(&self) -> Option<HotkeySpec>;
    fn apply_config(&self, config: &AppConfig);
    fn on_hotkey(&self);
    fn shutdown(&self);
}

#[derive(Default)]
pub struct ModuleRegistry {
    modules: Vec<Box<dyn PowerModule>>,
}

impl ModuleRegistry {
    pub fn new() -> Self {
        Self {
            modules: Vec::new(),
        }
    }

    pub fn register(&mut self, module: Box<dyn PowerModule>) {
        self.modules.push(module);
    }

    pub fn apply_config_all(&self, config: &AppConfig) {
        for m in &self.modules {
            m.apply_config(config);
        }
    }

    pub fn dispatch_hotkey(&self, id: ModuleId) {
        if let Some(m) = self.modules.iter().find(|m| m.id() == id)
            && m.is_enabled()
        {
            m.on_hotkey();
        }
    }

    pub fn active_hotkeys(&self) -> Vec<(ModuleId, HotkeySpec)> {
        self.modules
            .iter()
            .filter(|m| m.is_enabled())
            .filter_map(|m| m.hotkey().map(|hk| (m.id(), hk)))
            .collect()
    }

    pub fn metas(&self) -> Vec<ModuleMeta> {
        self.modules.iter().map(|m| m.meta()).collect()
    }

    pub fn shutdown_all(&self) {
        for m in &self.modules {
            m.shutdown();
        }
    }
}
