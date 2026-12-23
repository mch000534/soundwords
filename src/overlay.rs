use anyhow::{Context, Result};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApp, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::app::State;
use crate::language::t;
use crate::settings::Position;

const LABEL: &str = "overlay";

/// A display's usable area below the menu bar, in points.
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Area {
    fn contains(&self, point: Position) -> bool {
        (self.x..self.x + self.width).contains(&point.x)
            && (self.y - 50.0..self.y + self.height).contains(&point.y)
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

/// Moves the captions to the saved position, or to the top of the main display.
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
    let saved = settings
        .position
        .and_then(|at| Some((displays.iter().find(|display| display.contains(at))?, at)));
    let main = window
        .primary_monitor()?
        .as_ref()
        .map(area)
        .context(t("找不到螢幕", "No display found"))?;
    let (display, top) = saved.unwrap_or_else(|| {
        (
            &main,
            Position {
                x: main.x + main.width / 2.0,
                y: main.y,
            },
        )
    });

    let width = display.width * settings.style.width.clamp(0.2, 1.0);
    window.set_size(LogicalSize::new(width, display.height * 0.6))?;
    window.set_position(LogicalPosition::new(top.x - width / 2.0, top.y))?;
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
            settings.position = Some(Position {
                x: origin.x + size.width / 2.0,
                y: origin.y,
            })
        })?;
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
