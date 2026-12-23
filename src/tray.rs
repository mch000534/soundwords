use anyhow::Result;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, Wry, include_image};

use crate::app::{self, Notice, State};
use crate::settings::Display;
use crate::{captions, overlay};

struct Tray {
    icon: TrayIcon,
    listen: MenuItem<Wry>,
    displays: [(Display, CheckMenuItem<Wry>); 3],
    unlock: CheckMenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let check =
        |id: &str, text: &str| CheckMenuItem::with_id(app, id, text, true, false, None::<&str>);

    let listen = item("listen", "開始收音")?;
    let displays = [
        (Display::Source, check("source", "只顯示原文")?),
        (Display::Translation, check("translation", "只顯示譯文")?),
        (Display::Both, check("both", "原文和譯文")?),
    ];
    let unlock = check("unlock", "移動字幕")?;
    let display = Submenu::with_items(
        app,
        "顯示",
        true,
        &[&displays[0].1, &displays[1].1, &displays[2].1],
    )?;
    let menu = Menu::with_items(
        app,
        &[
            &listen,
            &PredefinedMenuItem::separator(app)?,
            &display,
            &unlock,
            &item("reset", "字幕回到螢幕頂部")?,
            &PredefinedMenuItem::separator(app)?,
            &item("settings", "設定…")?,
            &item("quit", "結束")?,
        ],
    )?;
    let icon = TrayIconBuilder::new()
        .icon_templated(include_image!("icons/tray-idle.png"))
        .tooltip("即時字幕")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| {
            if let Err(error) = choose(app, event.id().as_ref()) {
                app::notify(app, Notice::Error, &format!("{error:#}"));
            }
        })
        .build(app)?;
    app.manage(Tray {
        icon,
        listen,
        displays,
        unlock,
    });
    sync(app);
    Ok(())
}

fn choose(app: &AppHandle, id: &str) -> Result<()> {
    let state = app.state::<State>();
    let show = |display| app::change_settings(app, |settings| settings.display = display);
    match id {
        "listen" if state.listening() => captions::stop(app),
        "listen" => captions::start(app),
        "source" => show(Display::Source)?,
        "translation" => show(Display::Translation)?,
        "both" => show(Display::Both)?,
        "unlock" => overlay::set_unlocked(app, !state.unlocked())?,
        "reset" => overlay::reset_position(app)?,
        "settings" => app::open_settings(app)?,
        "quit" => captions::quit(app),
        _ => {}
    }
    sync(app);
    Ok(())
}

/// Makes the menu bar item reflect what the app is doing.
pub fn sync(app: &AppHandle) {
    let (Some(tray), state) = (app.try_state::<Tray>(), app.state::<State>()) else {
        return;
    };
    let listening = state.listening();
    let image = if listening {
        include_image!("icons/tray-active.png")
    } else {
        include_image!("icons/tray-idle.png")
    };
    let _ = tray.icon.set_icon_templated(Some(image));
    let _ = tray.listen.set_text(if listening {
        "停止收音"
    } else {
        "開始收音"
    });
    let _ = tray.unlock.set_checked(state.unlocked());
    let display = state.settings().display;
    for (kind, item) in &tray.displays {
        let _ = item.set_checked(*kind == display);
    }
}
