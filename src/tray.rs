use anyhow::Result;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager, Wry, include_image};

use crate::app::{self, Notice, State};
use crate::language::t;
use crate::recorder::RecordOptions;
use crate::settings::Display;
use crate::{captions, dictation, overlay, prompter, quit, updates};

unsafe extern "C" {
    fn come_forward();
}

struct Tray {
    icon: TrayIcon,
    menu: Menu<Wry>,
    /// Only in the menu while there is a new version.
    update: MenuItem<Wry>,
    listen: MenuItem<Wry>,
    dictate: MenuItem<Wry>,
    display: Submenu<Wry>,
    displays: [(Display, CheckMenuItem<Wry>); 3],
    position: Submenu<Wry>,
    unlock: CheckMenuItem<Wry>,
    reset: MenuItem<Wry>,
    files: MenuItem<Wry>,
    prompter: MenuItem<Wry>,
    records: MenuItem<Wry>,
    settings: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> Result<()> {
    // `sync` fills in the texts, in the current language.
    let item = |id: &str| MenuItem::with_id(app, id, "", true, None::<&str>);
    let check = |id: &str| CheckMenuItem::with_id(app, id, "", true, false, None::<&str>);

    let update = item("update")?;
    let listen = item("listen")?;
    let dictate = item("dictate")?;
    let displays = [
        (Display::Source, check("source")?),
        (Display::Translation, check("translation")?),
        (Display::Both, check("both")?),
    ];
    let unlock = check("unlock")?;
    let display = Submenu::with_items(
        app,
        "",
        true,
        &[&displays[0].1, &displays[1].1, &displays[2].1],
    )?;
    let (reset, settings, quit) = (item("reset")?, item("settings")?, item("quit")?);
    let (files, prompter, records) = (item("files")?, item("prompter")?, item("records")?);
    let position = Submenu::with_items(app, "", true, &[&unlock, &reset])?;
    let menu = Menu::with_items(
        app,
        &[
            &listen,
            &display,
            &position,
            &PredefinedMenuItem::separator(app)?,
            &dictate,
            &files,
            &prompter,
            &records,
            &PredefinedMenuItem::separator(app)?,
            &settings,
            &quit,
        ],
    )?;
    let icon = TrayIconBuilder::new()
        .icon_templated(include_image!("icons/tray-idle.png"))
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| {
            if let Err(error) = choose(app, event.id().as_ref()) {
                app::notify_error(app, &error);
            }
        })
        .build(app)?;
    app.manage(Tray {
        icon,
        menu,
        update,
        listen,
        dictate,
        display,
        displays,
        position,
        unlock,
        reset,
        files,
        prompter,
        records,
        settings,
        quit,
    });
    sync(app);
    Ok(())
}

fn label(display: Display) -> &'static str {
    match display {
        Display::Source => t("只顯示原文", "Original Only"),
        Display::Translation => t("只顯示譯文", "Translation Only"),
        Display::Both => t("原文和譯文", "Original and Translation"),
    }
}

/// Carries out a menu item, or the action of a keyboard shortcut.
pub fn choose(app: &AppHandle, id: &str) -> Result<()> {
    let state = app.state::<State>();
    let show = |display| app::change_settings(app, |settings| settings.display = display);
    match id {
        "listen" if state.listening() => captions::stop(app),
        "listen" => captions::start(app),
        "dictate" => dictation::toggle(app),
        "source" => show(Display::Source)?,
        "translation" => show(Display::Translation)?,
        "both" => show(Display::Both)?,
        "next-display" => {
            let next = match state.settings().display {
                Display::Source => Display::Translation,
                Display::Translation => Display::Both,
                Display::Both => Display::Source,
            };
            show(next)?;
            // Without a caption on screen, nothing else would show that it changed.
            app::notify(app, Notice::Info, label(next));
        }
        "unlock" => overlay::set_unlocked(app, !state.unlocked())?,
        "reset" => overlay::reset_position(app)?,
        "settings" => {
            app::open_settings(app)?;
            unsafe { come_forward() }
        }
        // Both are panels of the settings window.
        "files" | "records" => {
            app::open_settings(app)?;
            app.emit_to("settings", "open-tab", id)?;
            unsafe { come_forward() }
        }
        "prompter" => prompter::open(app)?,
        "update" => updates::open(app)?,
        "quit" => quit::quit(app),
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
    let dictating = state.dictation.busy();
    let filming = state.prompter.filming();
    let prompting = state.prompter.busy() || filming;
    let image = if listening || dictating || prompting {
        include_image!("icons/tray-active.png")
    } else {
        include_image!("icons/tray-idle.png")
    };
    let _ = tray.icon.set_icon_templated(Some(image));
    let record = *state.record.lock().unwrap();
    let _ = tray.icon.set_title(Some(match (listening, record) {
        _ if dictating => t("語音輸入中", "Voice input"),
        _ if filming => t("錄影中", "Filming"),
        _ if state.prompter.recording() => t("錄音中", "Recording"),
        (true, RecordOptions { audio: true, .. }) => t("錄音中", "Recording"),
        (true, RecordOptions { text: true, .. }) => t("記錄中", "Saving text"),
        (true, _) if state.settings().records.keep => t("記錄中", "Saving text"),
        _ => "",
    }));
    let _ = tray.listen.set_text(if listening {
        t("停止收音", "Stop Listening")
    } else {
        t("開始收音", "Start Listening")
    });
    let _ = tray.dictate.set_text(if dictating {
        t("完成語音輸入", "Finish Voice Input")
    } else {
        t("語音輸入", "Voice Input")
    });
    let _ = tray.dictate.set_enabled(state.settings().dictation.enabled);
    let _ = tray.icon.set_tooltip(Some(t("有聲有字", "SoundWords")));
    let _ = tray.display.set_text(t("顯示內容", "Show"));
    let _ = tray.position.set_text(t("字幕位置", "Caption Position"));
    let _ = tray.unlock.set_text(t("移動字幕", "Move Captions"));
    let _ = tray
        .reset
        .set_text(t("還原字幕位置", "Reset Caption Position"));
    let _ = tray.files.set_text(t("檔案轉錄…", "Transcribe Files…"));
    let _ = tray
        .records
        .set_text(t("紀錄與錄音…", "History & Recordings…"));
    let _ = tray.prompter.set_text(t("提詞器…", "Teleprompter…"));
    let _ = tray.settings.set_text(t("設定…", "Settings…"));
    let _ = tray.quit.set_text(t("結束", "Quit"));
    let listed = tray.menu.get("update").is_some();
    if let Some(version) = updates::news(&state) {
        let text = t("下載新版本", "Download Version");
        let _ = tray.update.set_text(format!("{text} {version}…"));
        if !listed {
            let _ = tray.menu.prepend(&tray.update);
        }
    } else if listed {
        let _ = tray.menu.remove(&tray.update);
    }
    let _ = tray.unlock.set_checked(state.unlocked());
    let display = state.settings().display;
    for (kind, item) in &tray.displays {
        let _ = item.set_text(label(*kind));
        let _ = item.set_checked(*kind == display);
    }
}
