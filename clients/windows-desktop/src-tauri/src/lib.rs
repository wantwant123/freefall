mod foreground;
mod session;
mod settings;
mod shell;
mod takeover;
mod workflow;
use shell::Status;

use serde_json::{Value, json};
use session::{Control, Request, run};
use settings::Profile;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{Sender, channel},
};
use tauri::{Manager, State, ipc::Channel};

struct Job {
    pause: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    reply: Sender<(String, bool)>,
}
type Active = Mutex<Option<Job>>;

#[tauri::command]
fn profile(window: tauri::WebviewWindow) -> Result<Option<Value>, String> {
    let saved = settings::load()?.map(|p| p.public());
    // An HWND can exist before WebView2 has even created the renderer.
    // Signal readiness to the installer check only on Vue's first IPC call.
    if std::env::args_os().nth(1).is_some_and(|s| s == "--ui-smoke-test") {
        window
            .set_title("Freefall Desktop - ready")
            .map_err(|e| e.to_string())?;
    }
    Ok(saved)
}

#[tauri::command]
fn save_profile(profile: Profile, reuse: bool) -> Result<Value, String> {
    let profile = profile.resolve(reuse, false)?;
    settings::save(&profile)?;
    Ok(profile.public())
}

#[tauri::command]
async fn check_model(profile: Profile, reuse: bool, listing: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = profile.resolve(reuse, listing)?;
        let output = p
            .command(if listing { "models" } else { "probe" })?
            .output()
            .map_err(|_| "服务启动失败")?;
        if !output.status.success() {
            return Err("内置模型检查未能启动，请检查安装文件。".to_string());
        }
        serde_json::from_slice(&output.stdout).map_err(|_| "未收到有效的检测结果".into())
    })
    .await
    .map_err(|_| "无法运行检测")?
}

#[tauri::command]
fn applications() -> Vec<session::App> {
    session::apps()
}

#[tauri::command]
fn stop(active: State<'_, Active>) {
    if let Some(job) = active.lock().unwrap().as_ref() {
        job.cancel.store(true, Ordering::Release);
    }
}

#[tauri::command]
fn pause(active: State<'_, Active>) {
    if let Some(job) = active.lock().unwrap().as_ref() {
        job.pause.store(true, Ordering::Release);
    }
}

#[tauri::command]
fn answer(active: State<'_, Active>, id: String, allow: bool) {
    if let Some(job) = active.lock().unwrap().as_ref() {
        let _ = job.reply.send((id, allow));
    }
}

#[tauri::command]
async fn start(
    app: tauri::AppHandle,
    active: State<'_, Active>,
    request: Request,
    events: Channel<Value>,
) -> Result<(), String> {
    let p = if request.demo {
        Profile::demo()
    } else {
        settings::load()?.ok_or("请先配置模型")?.resolve(false, false)?
    };
    let (reply, replies) = channel();
    let manual = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = active.lock().unwrap();
        if slot.is_some() {
            return Err("已有任务正在运行".into());
        }
        *slot = Some(Job {
            pause: manual.clone(),
            cancel: cancel.clone(),
            reply,
        });
    }
    shell::status(&app, Status::Running);
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        run(
            p,
            request,
            Control {
                cancel,
                replies,
                manual,
            },
            |v| {
                match v["kind"].as_str() {
                    Some("confirm") => shell::status(&handle, Status::Confirm),
                    Some("paused") => shell::status(&handle, Status::Paused),
                    Some("dismiss" | "resumed") => shell::status(&handle, Status::Running),
                    _ => {}
                }
                events.send(v).map_err(|_| "已失去界面连接".into())
            },
        )
    })
    .await;
    *active.lock().unwrap() = None;
    shell::status(&app, Status::Idle);
    result.map_err(|_| "任务线程异常退出")?
}

pub fn builder() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            shell::activate(app, args.get(1).map(String::as_str));
        }))
        .manage(Mutex::new(shell::Layout::default()))
        .setup(|app| {
            // Without a tray, leave the window closable and never hide it.
            if let Err(err) = shell::install(app.handle()) {
                eprintln!("Tray unavailable: {err}");
            }
            if std::env::args_os().nth(1).is_some_and(|s| s == "--floating") {
                shell::activate(app.handle(), Some("--floating"));
            }
            Ok(())
        })
        .manage(Active::default())
        .on_page_load(|webview, payload| {
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Started) {
                stop(webview.state::<Active>());
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                stop(window.state::<Active>());
                if shell::hide(window.app_handle()) {
                    api.prevent_close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            shell::window_action,
            profile,
            save_profile,
            applications,
            check_model,
            workflow::prepare_workflow,
            start,
            stop,
            pause,
            answer
        ])
}

/// Installed-package smoke test. No credentials, user windows or input devices.
pub fn smoke() -> Result<(), String> {
    let (_tx, replies) = channel();
    let req = Request {
        text: "demo".into(),
        steps: vec![],
        demo: true,
        mode: freefall_client_core::protocol::Mode::DryRun,
        target: None,
    };
    let mut seen = Vec::new();
    let events = Mutex::new(&mut seen);
    run(
        Profile::demo(),
        req,
        Control {
            manual: Default::default(),
            cancel: Default::default(),
            replies,
        },
        |v| {
            events.lock().unwrap().push(v);
            Ok(())
        },
    )?;
    if !seen.iter().any(|v| v["kind"] == "action" && v["ok"] == json!(true)) {
        return Err("no demo action".into());
    }
    Ok(())
}

#[test]
#[ignore = "needs the brain in FREEFALL_TEST_PYTHON"]
fn offline_demo() {
    smoke().unwrap();
}
