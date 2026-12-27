use anyhow::{Error, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::app::State;
use crate::language::t;
use crate::settings::Settings;
use crate::{app, dictation, tray, typing};

/// Key combinations that work in every app, such as `Control+Alt+Super+KeyL`; `None` turns one
/// off. Keys are named by their position, as in the web's `KeyboardEvent.code`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcuts {
    pub listen: Option<String>,
    pub display: Option<String>,
    pub unlock: Option<String>,
    pub settings: Option<String>,
    pub prompter: Option<String>,
}

impl Default for Shortcuts {
    fn default() -> Self {
        // Three modifiers, as a global shortcut takes the keys away from every other app.
        let keys = |key: &str| Some(format!("Control+Alt+Super+{key}"));
        Self {
            listen: keys("KeyL"),
            display: keys("KeyD"),
            unlock: keys("KeyM"),
            settings: keys("KeyS"),
            prompter: keys("KeyP"),
        }
    }
}

impl Shortcuts {
    /// Pairs each combination with the menu bar action it triggers.
    fn actions(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("listen", &self.listen),
            ("next-display", &self.display),
            ("unlock", &self.unlock),
            ("settings", &self.settings),
            ("prompter", &self.prompter),
        ]
        .into_iter()
        .filter_map(|(action, keys)| Some((action, keys.as_deref()?)))
    }
}

/// Call this whenever voice input has begun or ended. Goes by whether it is running once the main thread gets to
/// it, so that the end of one cannot undo the start of the next.
pub fn follow_dictation(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        set_escape(&handle, handle.state::<State>().dictation.busy());
        tray::sync(&handle);
    });
}

/// Esc cancels voice input, and belongs to the other apps the rest of the time.
fn set_escape(app: &AppHandle, on: bool) {
    let shortcuts = app.global_shortcut();
    let result = match (on, shortcuts.is_registered("Escape")) {
        (true, false) => shortcuts.on_shortcut("Escape", |app, _, event| {
            if event.state == ShortcutState::Pressed {
                dictation::cancel(app);
            }
        }),
        (false, true) => shortcuts.unregister("Escape"),
        _ => Ok(()),
    };
    if let Err(error) = result {
        eprintln!("shortcuts: {error}");
    }
}

/// Replaces the active shortcuts. One that cannot be used does not hold back the others.
pub fn apply(app: &AppHandle, settings: &Settings) -> Result<()> {
    pause(app)?;
    let mut result = Ok(());
    for (action, keys) in settings.shortcuts.actions() {
        let registered = app
            .global_shortcut()
            .on_shortcut(keys, move |app, _, event| {
                if event.state == ShortcutState::Pressed
                    && let Err(error) = tray::choose(app, action)
                {
                    app::notify_error(app, &error);
                }
            });
        if let Err(error) = registered {
            result = result.and(Err(Error::new(error).context(t(
                "無法使用這個快捷鍵，請換另一個組合",
                "This shortcut cannot be used; choose another combination",
            ))));
        }
    }
    // Went with the others.
    follow_dictation(app);
    typing::watch_control(app, settings.dictation.enabled, dictation::control);
    result
}

/// Turns the shortcuts off, so that their keys reach the settings window while it records one.
pub fn pause(app: &AppHandle) -> Result<()> {
    typing::watch_control(app, false, dictation::control);
    Ok(app.global_shortcut().unregister_all()?)
}

#[cfg(test)]
mod tests {
    use tauri_plugin_global_shortcut::Shortcut;

    use super::*;

    #[test]
    fn defaults_are_valid_and_distinct() {
        let shortcuts = Shortcuts::default();
        let mut ids: Vec<u32> = shortcuts
            .actions()
            .map(|(_, keys)| keys.parse::<Shortcut>().unwrap().id())
            .collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 5);
    }

    #[test]
    fn a_removed_shortcut_stays_removed() {
        let shortcuts: Shortcuts = serde_json::from_str(r#"{"listen":null}"#).unwrap();
        assert_eq!(shortcuts.listen, None);
        assert_eq!(shortcuts.display, Shortcuts::default().display);
        assert_eq!(shortcuts.actions().count(), 4);
    }
}
