use crate::settings::Profile;
use freefall_client_core::{
    Client, ClientConfig,
    backend::Backends,
    fakes, owner,
    privacy::{CaptureScope, TargetBinding},
    protocol::{BrainEvent, Mode},
    session::UserMonitor,
    transport::WsTransport,
};
use freefall_windows::{CLIENT_NAME, brain::StartedBrain};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};

#[derive(Serialize)]
pub struct App {
    id: String,
    name: String,
    title: String,
    #[serde(skip)]
    binding: TargetBinding,
}

#[cfg(windows)]
pub fn apps() -> Vec<App> {
    use freefall_windows::{win::probe, winlist};
    let mut apps = Vec::new();
    let start = probe::memo_start_time();
    for w in probe::raw_windows()
        .iter()
        .filter(|w| w.on_screen() && !w.tool && !winlist::is_shell_window(&w.class))
    {
        let (pid, _) = winlist::owner(w);
        if pid == std::process::id() || apps.iter().any(|a: &App| a.binding.pid == pid) {
            continue;
        }
        let Some(start_time) = start(pid) else { continue };
        let Some(path) = probe::image_path(pid) else { continue };
        let name = path.rsplit('\\').next().unwrap_or_default().to_string();
        let windows = winlist::window_infos(std::slice::from_ref(w), &start);
        // Retain CLI refusals for shared hosts such as Windows Terminal.
        if winlist::find_target(&windows, &name, &probe::image_path).is_err() {
            continue;
        }
        let title = probe::title(w.hwnd);
        if title.trim().is_empty() {
            continue;
        }
        apps.push(App {
            id: format!("{pid}-{start_time}"),
            name,
            title,
            binding: TargetBinding { pid, start_time },
        });
    }
    apps
}

#[cfg(not(windows))]
pub fn apps() -> Vec<App> {
    vec![]
}

#[derive(Deserialize)]
pub struct Request {
    pub text: String,
    pub demo: bool,
    pub background: bool,
    pub target: Option<String>,
}

pub struct Control {
    pub cancel: Arc<AtomicBool>,
    pub replies: Receiver<(String, bool)>,
}

impl Control {
    fn check(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Acquire) {
            Err("已停止".into())
        } else {
            Ok(())
        }
    }
}

// The windowing runtime owns the GUI thread and process DPI awareness.
// Balance every task's COM initialization on its blocking worker, after the
// capture and accessibility objects have been dropped.
#[cfg(windows)]
struct Apartment(std::marker::PhantomData<std::rc::Rc<()>>);

#[cfg(windows)]
impl Apartment {
    fn enter() -> Result<Self, String> {
        use windows_sys::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: no reserved data, called only on the session worker.
        let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
        if hr < 0 {
            return Err(format!("无法初始化 Windows 自动化服务 ({hr:#x})"));
        }
        Ok(Self(std::marker::PhantomData))
    }
}
#[cfg(windows)]
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: this guard is not Send and initialization succeeded.
        unsafe { windows_sys::Win32::System::Com::CoUninitialize() };
    }
}

type Sources = (Backends, Option<UserMonitor>);

#[cfg(windows)]
fn sources(target: Option<TargetBinding>, background: bool) -> Result<Sources, String> {
    use freefall_windows::win;
    let backends = win::backends(target, background)?;
    let monitor = win::monitor::Monitor::start().map_err(|_| "无法监听紧急停止快捷键，任务未启动")?;
    Ok((backends, Some(Box::new(move || monitor.drain()))))
}

#[cfg(not(windows))]
fn sources(_: Option<TargetBinding>, _: bool) -> Result<Sources, String> {
    Err("仅支持 Windows".into())
}

pub fn run(
    profile: Profile,
    request: Request,
    control: Control,
    emit: impl Fn(Value) -> Result<(), String>,
) -> Result<(), String> {
    if request.text.trim().is_empty() || request.text.len() > 16000 {
        return Err("请输入有效的任务内容".into());
    }
    if request.demo != (profile.vendor == "fake") || request.demo && (request.background || request.target.is_some()) {
        return Err("演示只允许模拟桌面和模拟执行".into());
    }
    if request.background && request.target.is_none() {
        return Err("后台执行必须指定应用".into());
    }
    let note = |text: &str| emit(json!({"kind":"step","text":text}));
    note("正在启动本地服务")?;
    let addr = TcpListener::bind("127.0.0.1:0")
        .and_then(|s| s.local_addr())
        .map_err(|_| "无法分配本地端口")?;
    let secret = owner::random_hex()?;
    let mut cmd = profile.command("serve")?;
    cmd.arg(addr.port().to_string()).env(owner::TOKEN_ENV, &secret);
    let _brain = StartedBrain::start(cmd, addr, Duration::from_secs(25))
        .map_err(|_| "内置服务启动失败，请检查安装文件和 Windows 应用控制记录。")?;
    control.check()?;
    let mut cfg = ClientConfig::new(CLIENT_NAME);
    cfg.owner_token = Some(secret);
    cfg.mode = if request.background {
        Mode::Background
    } else {
        Mode::DryRun
    };
    let target = request
        .target
        .as_ref()
        .map(|id| {
            apps()
                .into_iter()
                .find(|a| &a.id == id)
                .ok_or("应用已关闭、最小化或重新启动，请重新选择")
        })
        .transpose()?;
    #[cfg(windows)]
    let _apartment = if request.demo { None } else { Some(Apartment::enter()?) };
    let (backends, monitor) = if request.demo {
        (fakes::backends(None).0, None)
    } else {
        sources(target.as_ref().map(|a| a.binding), request.background)?
    };
    if let Some(app) = &target {
        let display = freefall_client_core::privacy::private_display(
            app.binding,
            &backends.capture.displays(),
            &backends.capture.windows(),
        )
        .ok_or("找不到应用所在的显示器")?;
        cfg.scope = CaptureScope::Private {
            display,
            binding: app.binding,
            name: app.name.clone(),
        };
    }
    let ws = WsTransport::connect(&owner::url(addr), Duration::from_secs(5))?;
    let mut client = Client::new(cfg, ws, backends);
    if let Some(monitor) = monitor {
        client.set_user_monitor(monitor);
    }
    client.enable_dialogs(control.cancel.clone());
    let info = client.start(Duration::from_secs(5))?;
    if info.provider.as_deref() != Some(&profile.spec())
        || info.decider.as_deref() != Some("local")
        || info.stt.as_deref() != Some("off")
    {
        return Err("服务配置与所选模型不一致，未共享屏幕。".into());
    }
    note("本地服务已验证")?;
    let poll = |c: &mut Client<WsTransport>| -> Result<(), String> {
        c.poll_user()?;
        if c.stopped() {
            return Err("已停止".into());
        }
        control.check()
    };
    let ask =
        |c: &mut Client<WsTransport>, id: &str, message: String, seconds: f64, share: bool| -> Result<bool, String> {
            let until = Instant::now() + Duration::from_secs_f64(seconds.clamp(0., 30.));
            emit(json!({"kind":"confirm","id":id,"text":message,"seconds":seconds.clamp(0.,30.),"share":share}))?;
            let allow = loop {
                poll(c)?;
                if Instant::now() >= until || c.dialog_expired() {
                    break false;
                }
                match control.replies.recv_timeout(Duration::from_millis(50)) {
                    Ok((reply, answer)) if reply == id => break answer && Instant::now() < until,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break false,
                    _ => {}
                }
            };
            emit(json!({"kind":"dismiss"}))?;
            poll(c)?;
            Ok(allow)
        };
    if !request.demo {
        let scope = target
            .as_ref()
            .map(|a| {
                format!(
                    "{}（进程 {}）在所选显示器上的所有可见窗口及控件文本",
                    a.name, a.binding.pid
                )
            })
            .unwrap_or_else(|| "整个主显示器上的画面".into());
        let action = if request.background {
            "允许对该应用执行实际操作。"
        } else {
            "只模拟，不点击或输入。"
        };
        let message = format!(
            "将任务内容和{scope}交给 {}（{}）。{action}任务结束即停止共享。",
            profile.spec(),
            profile.url
        );
        if !ask(&mut client, &owner::random_hex()?, message, 30., true)? {
            return Err("已取消共享，未发送画面".into());
        }
    }
    poll(&mut client)?;
    if !client.capture_once()? {
        return Err("无法捕获目标，请确保应用窗口可见。".into());
    }
    poll(&mut client)?;
    client.send_text(&request.text)?;
    note(if request.demo {
        "已载入演示画面，未读取真实桌面"
    } else {
        "已提交任务，正在分析画面"
    })?;
    let start = Instant::now();
    let mut last_frame = start;
    let mut lines = std::collections::HashMap::new();
    let mut task_id = None;
    while start.elapsed() < Duration::from_secs(180) {
        poll(&mut client)?;
        let event = client.pump(Duration::from_millis(75))?;
        poll(&mut client)?;
        if let Some(BrainEvent::Commands(ref cmds)) = event {
            for cmd in &cmds.cmds {
                lines.insert(cmd.cmd_id.clone(), cmd.line.clone());
            }
        }
        for result in client.results.drain(..) {
            let action = lines.remove(&result.cmd_id).unwrap_or(result.cmd_id);
            emit(json!({"kind":"action","text":action,"ok":result.ok,"error":result.error}))?;
        }
        match event {
            Some(BrainEvent::ConfirmRequest(r)) => {
                let yes = ask(&mut client, &r.confirm_id, r.summary, r.countdown_s, false)?;
                let approved = client.reply_dialog(&r.confirm_id, yes)?;
                note(if approved {
                    "已允许本次操作"
                } else {
                    "已拒绝本次操作"
                })?;
            }
            Some(BrainEvent::Say(s)) => emit(json!({"kind":"say","text":s.text}))?,
            Some(BrainEvent::Error(e)) => return Err(format!("{} · {}", e.code, e.message)),
            Some(BrainEvent::TaskUpdated(t)) if t.origin.as_deref() != Some("model") => {
                if task_id.get_or_insert_with(|| t.task_id.clone()) != &t.task_id {
                    continue;
                }
                if t.state == "stopped" {
                    return Err("服务已终止任务".into());
                }
                if t.state == "done" {
                    if let Some(summary) = t.notes.last()
                        && !summary.is_empty()
                        && !matches!(summary.as_str(), "asked" | "done")
                        && client.said.last() != Some(summary)
                    {
                        emit(json!({"kind":"say","text":summary}))?;
                    }
                    return Ok(());
                }
            }
            _ => {}
        }
        if last_frame.elapsed() >= Duration::from_secs(1) {
            if !client.capture_once()? {
                return Err("目标不可见或进程已变化，已停止共享。".into());
            }
            last_frame = Instant::now();
        }
    }
    Err("任务超过三分钟，已停止".into())
}
