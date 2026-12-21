//! The macOS menu bar. Without it, even Cmd+C and Cmd+Q would not work.
//! Elsewhere the page handles the same shortcuts itself.

use std::sync::Arc;

use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, accelerator::Accelerator};
use tao::event_loop::EventLoopProxy;

use crate::UserEvent;

fn item(command: &str, text: &str, keys: &str) -> MenuItem {
    let accelerator: Accelerator = keys.parse().expect("shortcut is valid");
    MenuItem::with_id(command, text, true, Some(accelerator))
}

/// Installs the menu. The returned value must stay alive as long as the app.
pub fn install(proxy: EventLoopProxy<UserEvent>) -> muda::Result<Menu> {
    let separator = PredefinedMenuItem::separator;
    let app = Submenu::with_items(
        "peekmd",
        true,
        &[
            &PredefinedMenuItem::about(None, None),
            &separator(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &separator(),
            &PredefinedMenuItem::quit(None),
        ],
    )?;
    let file = Submenu::with_items(
        "File",
        true,
        &[
            &item("open", "Open…", "Cmd+O"),
            &item("reload", "Reload", "Cmd+R"),
            &separator(),
            &item("print", "Print…", "Cmd+P"),
            &separator(),
            &item("close", "Close Window", "Cmd+W"),
        ],
    )?;
    let edit = Submenu::with_items(
        "Edit",
        true,
        &[
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
            &separator(),
            &item("find", "Find…", "Cmd+F"),
            &item("find-next", "Find Next", "Cmd+G"),
            &item("find-previous", "Find Previous", "Cmd+Shift+G"),
        ],
    )?;
    let view = Submenu::with_items(
        "View",
        true,
        &[
            &item("outline", "Toggle Outline", "Cmd+\\"),
            &item("theme", "Switch Theme", "Cmd+Shift+T"),
            &separator(),
            &item("zoom-in", "Zoom In", "Cmd+="),
            &item("zoom-out", "Zoom Out", "Cmd+-"),
            &item("zoom-reset", "Actual Size", "Cmd+0"),
            &separator(),
            &PredefinedMenuItem::fullscreen(None),
        ],
    )?;
    let go = Submenu::with_items(
        "Go",
        true,
        &[
            &item("back", "Back", "Cmd+["),
            &item("forward", "Forward", "Cmd+]"),
        ],
    )?;
    let window = Submenu::with_items(
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(None),
            &PredefinedMenuItem::maximize(None),
            &separator(),
            &PredefinedMenuItem::bring_all_to_front(None),
        ],
    )?;

    let menu = Menu::with_items(&[&app, &file, &edit, &view, &go, &window])?;
    menu.init_for_nsapp();
    window.set_as_windows_menu_for_nsapp();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let _ = proxy.send_event(UserEvent::Menu(event.id.0));
    })));
    Ok(menu)
}
