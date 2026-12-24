use anyhow::{Context, Result};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApp, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::app::State;
use crate::language::t;
use crate::settings::{Place, Position, Settings};

const LABEL: &str = "overlay";

/// A part of the screen, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Area {
    fn contains(&self, point: Position) -> bool {
        (self.x..self.x + self.width).contains(&point.x)
            && (self.y - TOLERANCE..self.y + self.height).contains(&point.y)
    }
}

/// How far the captions can be dragged over the menu bar or the Dock.
const TOLERANCE: f64 = 50.0;
/// Room that captions at a side keep when dragged down.
const LOWEST: f64 = 200.0;

/// Where the window goes. `displays` are their usable areas, without the menu bar and the Dock.
fn frame(settings: &Settings, displays: &[Area], main: &Area) -> Area {
    let Settings { place, style, .. } = settings;
    let bottom = *place == Place::Bottom;
    let dragged = settings.position.and_then(|at| {
        // The bottom edge belongs to the display above it.
        let inside = Position {
            y: if bottom { at.y - TOLERANCE } else { at.y },
            ..at
        };
        Some((displays.iter().find(|area| area.contains(inside))?, at))
    });
    let display = dragged.map_or(main, |(display, _)| display);
    let width = display.width
        * if place.side() {
            style.side_width.clamp(0.1, 0.6)
        } else {
            style.width.clamp(0.2, 1.0)
        };
    let end = display.y + display.height;
    let at = dragged.map_or_else(
        || Position {
            x: match place {
                Place::Left => display.x + width / 2.0,
                Place::Right => display.x + display.width - width / 2.0,
                Place::Top | Place::Bottom => display.x + display.width / 2.0,
            },
            y: if bottom { end } else { display.y },
        },
        |(_, at)| at,
    );
    let (y, height) = if place.side() {
        // Down to the bottom of the screen, where the latest caption is.
        let y = at.y.clamp(display.y, (end - LOWEST).max(display.y));
        (y, end - y)
    } else {
        let height = display.height * 0.6;
        (if bottom { at.y - height } else { at.y }, height)
    };
    Area {
        x: at.x - width / 2.0,
        y,
        width,
        height,
    }
}

pub fn create(app: &AppHandle) -> Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay.html".into()))
        .title("字幕")
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .focused(false)
        .focusable(false)
        .accept_first_mouse(true)
        .visible(false)
        .build()?;
    window.set_ignore_cursor_events(true)?;

    // Tauri's own always-on-top level stays below the menu bar and other apps' full-screen spaces.
    let native = unsafe { &*window.ns_window()?.cast::<NSWindow>() };
    native.setLevel(NSStatusWindowLevel);
    native.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    place(app)?;
    native.orderFrontRegardless();
    Ok(())
}

/// Starts a native drag from the current mouse-down event. Tauri's own start_dragging
/// queues the request, by which time AppKit no longer has a current event and ignores it.
pub fn begin_drag(app: &AppHandle) -> Result<()> {
    let window = window(app)?;
    let native = unsafe { &*window.ns_window()?.cast::<NSWindow>() };
    let mtm = MainThreadMarker::new().context(t(
        "拖曳必須在主線程開始",
        "Dragging must start on the main thread",
    ))?;
    if let Some(event) = NSApp(mtm).currentEvent() {
        native.performWindowDragWithEvent(&event);
    }
    Ok(())
}

fn window(app: &AppHandle) -> Result<WebviewWindow> {
    app.get_webview_window(LABEL)
        .context(t("字幕視窗不存在", "The caption window does not exist"))
}

/// Moves the captions to where the user has dragged them, or to their edge of the main display.
pub fn place(app: &AppHandle) -> Result<()> {
    let window = window(app)?;
    let settings = app.state::<State>().settings();
    let area = |monitor: &tauri::Monitor| {
        let scale = monitor.scale_factor();
        let area = monitor.work_area();
        let (position, size) = (
            area.position.to_logical::<f64>(scale),
            area.size.to_logical::<f64>(scale),
        );
        Area {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        }
    };
    let displays: Vec<Area> = window.available_monitors()?.iter().map(area).collect();
    let main = window
        .primary_monitor()?
        .as_ref()
        .map(area)
        .context(t("找不到螢幕", "No display found"))?;
    let frame = frame(&settings, &displays, &main);
    window.set_size(LogicalSize::new(frame.width, frame.height))?;
    window.set_position(LogicalPosition::new(frame.x, frame.y))?;
    Ok(())
}

/// While unlocked the captions can be dragged; locking them saves where they are.
pub fn set_unlocked(app: &AppHandle, unlocked: bool) -> Result<()> {
    let window = window(app)?;
    let state = app.state::<State>();
    window.set_ignore_cursor_events(!unlocked)?;
    if !unlocked && state.unlocked() {
        let scale = window.scale_factor()?;
        let origin = window.outer_position()?.to_logical::<f64>(scale);
        let size = window.outer_size()?.to_logical::<f64>(scale);
        state.update(|settings| {
            let bottom = settings.place == Place::Bottom;
            settings.position = Some(Position {
                x: origin.x + size.width / 2.0,
                y: origin.y + if bottom { size.height } else { 0.0 },
            })
        })?;
        // At a side, the window has to end at the bottom of the screen again.
        place(app)?;
    }
    state.set_unlocked(unlocked);
    app.emit("unlocked", unlocked)?;
    Ok(())
}

pub fn reset_position(app: &AppHandle) -> Result<()> {
    app.state::<State>()
        .update(|settings| settings.position = None)?;
    place(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Area = Area {
        x: 0.0,
        y: 30.0,
        width: 1000.0,
        height: 900.0,
    };
    /// Below the main one.
    const SECOND: Area = Area {
        x: 0.0,
        y: 1030.0,
        width: 2000.0,
        height: 1000.0,
    };

    fn at(place: Place, position: Option<(f64, f64)>) -> [f64; 4] {
        let settings = Settings {
            place,
            position: position.map(|(x, y)| Position { x, y }),
            ..Settings::default()
        };
        let Area {
            x,
            y,
            width,
            height,
        } = frame(&settings, &[MAIN, SECOND], &MAIN);
        [x, y, width, height]
    }

    #[test]
    fn captions_are_at_their_edge_until_dragged() {
        assert_eq!(at(Place::Top, None), [100.0, 30.0, 800.0, 540.0]);
        assert_eq!(at(Place::Bottom, None), [100.0, 390.0, 800.0, 540.0]);
        assert_eq!(at(Place::Left, None), [0.0, 30.0, 250.0, 900.0]);
        assert_eq!(at(Place::Right, None), [750.0, 30.0, 250.0, 900.0]);
    }

    #[test]
    fn dragged_captions_stay_on_the_display_they_are_on() {
        assert_eq!(
            at(Place::Top, Some((1000.0, 1100.0))),
            [200.0, 1100.0, 1600.0, 600.0]
        );
        // Over the Dock of the main display.
        assert_eq!(
            at(Place::Bottom, Some((500.0, 960.0))),
            [100.0, 420.0, 800.0, 540.0]
        );
        assert_eq!(
            at(Place::Bottom, Some((1000.0, 2030.0))),
            [200.0, 1430.0, 1600.0, 600.0]
        );
        // A display that is gone.
        assert_eq!(at(Place::Top, Some((5000.0, 0.0))), at(Place::Top, None));
    }

    #[test]
    fn a_column_always_ends_at_the_bottom_of_the_screen() {
        assert_eq!(
            at(Place::Left, Some((300.0, 130.0))),
            [175.0, 130.0, 250.0, 800.0]
        );
        assert_eq!(
            at(Place::Left, Some((300.0, 900.0))),
            [175.0, 730.0, 250.0, 200.0]
        );
    }
}
