use crossbeam_channel::Sender;
use rusttoys_core::AppEvent;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub const ID_OPEN_FLYOUT: &str = "open_flyout";
pub const ID_OPEN_SETTINGS: &str = "open_settings";
pub const ID_QUIT: &str = "quit";

const TRAY_ICON_RGBA: &[u8] = include_bytes!("../assets/tray_32x32.rgba");

fn load_official_tray_icon() -> Icon {
    Icon::from_rgba(TRAY_ICON_RGBA.to_vec(), 32, 32).expect("valid tray RGBA icon")
}

pub struct TrayHandle {
    _icon: TrayIcon,
    item_flyout: MenuItem,
    item_settings: MenuItem,
    item_quit: MenuItem,
}

impl TrayHandle {
    pub fn set_english(&self, is_en: bool) {
        if is_en {
            self.item_flyout.set_text("Quick Access");
            self.item_settings.set_text("Settings");
            self.item_quit.set_text("Exit");
        } else {
            self.item_flyout.set_text("快速访问");
            self.item_settings.set_text("设置");
            self.item_quit.set_text("关闭");
        }
    }
}

pub fn create_tray_icon(event_tx: Sender<AppEvent>, is_en: bool) -> Result<TrayHandle, String> {
    let menu = Menu::new();

    let (lbl_flyout, lbl_settings, lbl_quit) = if is_en {
        ("Quick Access", "Settings", "Exit")
    } else {
        ("快速访问", "设置", "关闭")
    };

    let item_flyout = MenuItem::with_id(MenuId::new(ID_OPEN_FLYOUT), lbl_flyout, true, None);
    let item_settings = MenuItem::with_id(MenuId::new(ID_OPEN_SETTINGS), lbl_settings, true, None);
    let item_quit = MenuItem::with_id(MenuId::new(ID_QUIT), lbl_quit, true, None);

    menu.append_items(&[
        &item_flyout,
        &item_settings,
        &PredefinedMenuItem::separator(),
        &item_quit,
    ])
    .map_err(|e| format!("Tray menu: {e}"))?;

    let tx_menu = event_tx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev: MenuEvent| {
        match ev.id.0.as_str() {
            ID_OPEN_FLYOUT => {
                let _ = tx_menu.send(AppEvent::ToggleTrayFlyout);
            }
            ID_OPEN_SETTINGS => {
                let _ = tx_menu.send(AppEvent::ShowMainWindowPage(0));
            }
            ID_QUIT => {
                let _ = tx_menu.send(AppEvent::Quit);
            }
            _ => {}
        }
    })));

    let tx_icon = event_tx;
    TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| match ev {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } => {
            let _ = tx_icon.send(AppEvent::ToggleTrayFlyout);
        }
        TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => {
            let _ = tx_icon.send(AppEvent::ShowMainWindowPage(0));
        }
        _ => {}
    }));

    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(true)
        .with_tooltip("RustToys")
        .with_icon(load_official_tray_icon())
        .build()
        .map_err(|e| format!("TrayIconBuilder failed: {e}"))?;

    Ok(TrayHandle {
        _icon: icon,
        item_flyout,
        item_settings,
        item_quit,
    })
}
