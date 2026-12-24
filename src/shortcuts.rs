use anyhow::{Error, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::app::State;
use crate::dictation::{self, Mode};
use crate::language::t;
use crate::settings::Settings;
use crate::{app, tray};

/// Key combinations that work in every app, such as `Control+Alt+Super+KeyL`; `None` turns one
/// off. Keys are named by their position, as in the web's `KeyboardEvent.code`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcuts {
    pub listen: Option<String>,
    pub display: Option<String>,
    pub unlock: Option<String>,
    /// Voice input in the mode chosen in the settings.
    pub dictate: Option<String>,
    pub dictate_original: Option<String>,
    pub dictate_correct: Option<String>,
    pub dictate_written: Option<String>,
    pub dictate_translate: Option<String>,
    pub dictate_custom: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    /// A menu bar item.
    Menu(&'static str),
    Dictate(Option<Mode>),
}

impl Default for Shortcuts {
    fn default() -> Self {
        // Three modifiers, as a global shortcut takes the keys away from every other app.
        let keys = |key: &str| Some(format!("Control+Alt+Super+{key}"));
        Self {
            listen: keys("KeyL"),
            display: keys("KeyD"),
            unlock: keys("KeyM"),
            dictate: keys("KeyV"),
            dictate_original: None,
            dictate_correct: None,
            dictate_written: None,
            dictate_translate: None,
            dictate_custom: None,
        }
    }
}

impl Shortcuts {
    /// Pairs each combination with what it does.
    fn actions(&self) -> impl Iterator<Item = (Action, &str)> {
        let dictate = |mode| Action::Dictate(Some(mode));
        [
            (Action::Menu("listen"), &self.listen),
            (Action::Menu("next-display"), &self.display),
            (Action::Menu("unlock"), &self.unlock),
            (Action::Dictate(None), &self.dictate),
            (dictate(Mode::Original), &self.dictate_original),
            (dictate(Mode::Correct), &self.dictate_correct),
            (dictate(Mode::Written), &self.dictate_written),
            (dictate(Mode::Translate), &self.dictate_translate),
            (dictate(Mode::Custom), &self.dictate_custom),
        ]
        .into_iter()
        .filter_map(|(action, keys)| Some((action, keys.as_deref()?)))
    }
}

fn run(app: &AppHandle, action: Action, state: ShortcutState) {
    match (action, state) {
        (Action::Menu(item), ShortcutState::Pressed) => {
            if let Err(error) = tray::choose(app, item) {
                app::notify_error(app, &error);
            }
        }
        (Action::Dictate(mode), ShortcutState::Pressed) => dictation::press(app, mode, true),
        (Action::Dictate(_), ShortcutState::Released) => dictation::release(app),
        (Action::Menu(_), ShortcutState::Released) => {}
    }
}

/// Esc cancels voice input, and belongs to the other apps the rest of the time.
pub fn set_escape(app: &AppHandle, on: bool) {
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
        // Leaves the keys to other apps.
        if matches!(action, Action::Dictate(_)) && !settings.dictation.enabled {
            continue;
        }
        let registered = app
            .global_shortcut()
            .on_shortcut(keys, move |app, _, event| run(app, action, event.state));
        if let Err(error) = registered {
            result = result.and(Err(Error::new(error).context(t(
                "無法使用這個快捷鍵，請換另一個組合",
                "This shortcut cannot be used; choose another combination",
            ))));
        }
    }
    // Went with the others.
    if app.state::<State>().dictation.busy() {
        set_escape(app, true);
    }
    result
}

/// Turns the shortcuts off, so that their keys reach the settings window while it records one.
pub fn pause(app: &AppHandle) -> Result<()> {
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
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn a_removed_shortcut_stays_removed() {
        let shortcuts: Shortcuts = serde_json::from_str(r#"{"listen":null}"#).unwrap();
        assert_eq!(shortcuts.listen, None);
        assert_eq!(shortcuts.display, Shortcuts::default().display);
        assert_eq!(shortcuts.actions().count(), 3);
    }
}
