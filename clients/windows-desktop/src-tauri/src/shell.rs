//! Keep one WebView (and one task channel) alive in all three presentations.
use crate::{Active, stop};
use std::sync::Mutex;
use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, Wry,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const TRAY: &str = "freefall";
const FLOAT: LogicalSize<f64> = LogicalSize::new(400., 272.);
const MIN: LogicalSize<f64> = LogicalSize::new(820., 610.);
type Point = PhysicalPosition<i32>;

#[derive(Clone, Copy)]
struct MainBounds {
    position: Point,
    size: LogicalSize<f64>,
    maximized: bool,
}

#[derive(Default)]
pub struct Layout {
    // Some while floating, including when the floating panel is hidden.
    main: Option<MainBounds>,
    floating: Option<Point>,
}

fn fit(position: i32, origin: i32, span: u32, extent: u32) -> i32 {
    position.clamp(origin, origin + span.saturating_sub(extent) as i32)
}

fn place(win: &WebviewWindow, saved: Option<Point>, size: PhysicalSize<u32>) -> tauri::Result<()> {
    let monitors = win.available_monitors()?;
    let selected = saved.and_then(|p| {
        monitors.iter().find(|m| {
            let a = m.work_area();
            (a.position.x..a.position.x + a.size.width as i32).contains(&p.x)
                && (a.position.y..a.position.y + a.size.height as i32).contains(&p.y)
        })
    });
    let current = win.current_monitor()?;
    let Some(monitor) = selected.or(current.as_ref()) else {
        return win.center();
    };
    let a = monitor.work_area();
    let margin = (20. * monitor.scale_factor()) as i32;
    let p = saved.filter(|_| selected.is_some()).unwrap_or(Point::new(
        a.position.x + a.size.width as i32 - size.width as i32 - margin,
        a.position.y + margin,
    ));
    win.set_position(Point::new(
        fit(p.x, a.position.x, a.size.width, size.width),
        fit(p.y, a.position.y, a.size.height, size.height),
    ))
}

fn restore_main(win: &WebviewWindow, bounds: MainBounds) -> tauri::Result<()> {
    win.set_always_on_top(false)?;
    win.set_decorations(true)?;
    win.set_resizable(true)?;
    win.set_maximizable(true)?;
    win.set_min_size(Some(MIN))?;
    win.set_size(bounds.size)?;
    place(win, Some(bounds.position), win.outer_size()?)?;
    if bounds.maximized {
        win.maximize()?;
    }
    Ok(())
}

// Called only from native UI callbacks or synchronous window commands.
fn show(app: &AppHandle, floating: bool) -> tauri::Result<()> {
    let Some(win) = app.get_webview_window("main") else {
        return Ok(());
    };
    if win.is_minimized()? {
        win.unminimize()?;
    }
    let state = app.state::<Mutex<Layout>>();
    let mut layout = state.lock().unwrap();
    match (floating, layout.main) {
        (true, None) => {
            let maximized = win.is_maximized()?;
            if maximized {
                win.unmaximize()?;
            }
            let bounds = MainBounds {
                position: win.outer_position()?,
                size: win.inner_size()?.to_logical(win.scale_factor()?),
                maximized,
            };
            let switch = || -> tauri::Result<()> {
                win.set_min_size(None::<LogicalSize<f64>>)?;
                win.set_maximizable(false)?;
                win.set_resizable(false)?;
                win.set_decorations(false)?;
                win.set_size(FLOAT)?;
                win.set_always_on_top(true)?;
                place(&win, layout.floating, FLOAT.to_physical(win.scale_factor()?))
            };
            if let Err(error) = switch() {
                let _ = restore_main(&win, bounds);
                return Err(error);
            }
            layout.main = Some(bounds);
        }
        (false, Some(bounds)) => {
            layout.floating = win.outer_position().ok();
            restore_main(&win, bounds)?;
            layout.main = None;
        }
        (true, Some(_)) => place(&win, win.outer_position().ok(), win.outer_size()?)?,
        _ => {}
    }
    drop(layout);
    win.show()?;
    win.set_focus()
}

pub fn hide(app: &AppHandle) -> bool {
    app.try_state::<MenuItem<Wry>>().is_some() && app.get_webview_window("main").is_some_and(|w| w.hide().is_ok())
}

fn dispatch(app: &AppHandle, action: &str) -> Result<(), String> {
    match action {
        "main" => show(app, false),
        "float" => show(app, true),
        "hide" => {
            return hide(app)
                .then_some(())
                .ok_or_else(|| "系统托盘不可用，请使用最小化。".into());
        }
        "stop" => {
            stop(app.state::<Active>());
            Ok(())
        }
        "quit" => {
            stop(app.state::<Active>());
            app.exit(0);
            Ok(())
        }
        _ => return Err("未知的窗口操作".into()),
    }
    .map_err(|e| format!("窗口操作失败：{e}"))
}

#[tauri::command]
pub fn window_action(window: WebviewWindow, action: String) -> Result<(), String> {
    if action == "drag" {
        return window.start_dragging().map_err(|e| e.to_string());
    }
    dispatch(window.app_handle(), &action)
}

pub fn activate(app: &AppHandle, arg: Option<&str>) {
    let action = match arg {
        Some("--floating") => "float",
        Some("--ui-smoke-exit") if std::env::args_os().nth(1).is_some_and(|s| s == "--ui-smoke-test") => "quit",
        _ => "main",
    };
    let _ = dispatch(app, action);
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let Some(icon) = app.default_window_icon() else {
        return Ok(());
    };
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, id != "stop", None::<&str>);
    let main = item("main", "打开主窗口")?;
    let float = item("float", "显示悬浮窗")?;
    let hide = item("hide", "收起到托盘")?;
    let halt = item("stop", "停止当前任务")?;
    let quit = item("quit", "退出 Freefall")?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&main, &float, &hide, &halt, &sep, &quit])?;
    TrayIconBuilder::with_id(TRAY)
        .icon(icon.clone())
        .menu(&menu)
        .tooltip("Freefall · 空闲")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| {
            let _ = dispatch(app, e.id().as_ref());
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                let _ = dispatch(tray.app_handle(), "main");
            }
        })
        .build(app)?;
    app.manage(halt);
    Ok(())
}

#[derive(Clone, Copy)]
pub enum Status {
    Idle,
    Running,
    Paused,
    Confirm,
}

pub fn status(app: &AppHandle, status: Status) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let text = match status {
            Status::Idle => "Freefall · 空闲",
            Status::Paused => "Freefall · 已暂停，打开窗口继续",
            Status::Running => "Freefall · 任务运行中",
            Status::Confirm => "Freefall · 等待确认",
        };
        if let Some(item) = handle.try_state::<MenuItem<Wry>>() {
            let _ = item.set_enabled(!matches!(status, Status::Idle));
        }
        if let Some(tray) = handle.tray_by_id(TRAY) {
            let _ = tray.set_tooltip(Some(text));
        }
        // Bring a consent request back into view without switching modes.
        if matches!(status, Status::Confirm)
            && let Some(win) = handle.get_webview_window("main")
            && handle
                .state::<Active>()
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|j| !j.cancel.load(std::sync::atomic::Ordering::Acquire))
        {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn position_stays_on_the_monitors_work_area() {
        assert_eq!(fit(-2100, -1920, 1920, 600), -1920);
        assert_eq!(fit(-50, -1920, 1920, 600), -600);
        assert_eq!(fit(410, 0, 1920, 600), 410);
        assert_eq!(fit(123, 40, 600, 820), 40);
    }
}
