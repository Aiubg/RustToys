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
pub trait PowerModule: Send + Sync {
    fn id(&self) -> ModuleId;
    fn meta(&self) -> ModuleMeta;
    fn is_enabled(&self) -> bool;
    fn hotkey(&self) -> Option<HotkeySpec>;
    fn apply_config(&self, config: &AppConfig);
    fn on_hotkey(&self);
    fn shutdown(&self);
}
