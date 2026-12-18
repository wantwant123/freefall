use crate::{foreground, settings::Profile, takeover::Watch};
use freefall_client_core::{
    Client, ClientConfig,
    backend::Backends,
    fakes, owner,
    privacy::{CaptureScope, TargetBinding},
    protocol::{BrainEvent, Mode},
    safety::{Decision, InputArbiter},
    session::UserMonitor,
    transport::WsTransport,
};
use freefall_windows::{CLIENT_NAME, brain::StartedBrain};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    net::TcpListener,
    rc::Rc,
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
    pub(super) binding: TargetBinding,
    #[cfg(windows)]
    #[serde(skip)]
    pub(super) hwnd: isize,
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
        if pid == std::process::id() {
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
            id: format!("{pid}-{start_time}-{}", w.hwnd),
            hwnd: w.hwnd,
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
    #[serde(default)]
    pub steps: Vec<String>,
    pub text: String,
    pub demo: bool,
    pub mode: Mode,
    pub target: Option<String>,
}

pub struct Control {
    pub manual: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
    pub replies: Receiver<(String, bool)>,
}

impl Control {
    pub(super) fn check(&self) -> Result<(), String> {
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

impl Request {
    fn validate(&self, profile: &Profile) -> Result<(), String> {
        if !self.steps.is_empty()
            && (self.mode != Mode::Drive
                || self.demo
                || self.steps.len() > 200
                || self
                    .steps
                    .iter()
                    .any(|s| s.trim().is_empty() || s.chars().count() > 2000))
        {
            return Err("工作流需要选择前台应用，最多 200 步，每步限 2000 字".into());
        }
        if self.text.trim().is_empty() || self.text.len() > 16000 {
            return Err("请输入有效的任务内容".into());
        }
        if self.demo != (profile.vendor == "fake") || self.demo && (self.mode != Mode::DryRun || self.target.is_some())
        {
            return Err("演示只允许模拟桌面和模拟执行".into());
        }
        match self.mode {
            Mode::DryRun => Ok(()),
            Mode::Drive | Mode::Background if self.target.is_some() => Ok(()),
            _ => Err("实际执行必须选择具体应用".into()),
        }
    }
}

#[cfg(windows)]
fn monitor(mode: Mode) -> Result<UserMonitor, String> {
    use freefall_windows::win::monitor::Monitor;
    let monitor = if mode == Mode::Drive {
        Monitor::start_for_drive()
    } else {
        Monitor::start()
    }
    .map_err(|_| "无法监听紧急停止快捷键，任务未启动")?;
    Ok(Box::new(move || {
        let mut events = monitor.drain();
        if mode == Mode::DryRun {
            events.retain(|e| {
                matches!(
                    e.kind,
                    freefall_client_core::safety::UserEventKind::KeyDown { escape: true }
                )
            });
        }
        events
    }))
}

#[cfg(not(windows))]
fn monitor(_: Mode) -> Result<UserMonitor, String> {
    Err("仅支持 Windows".into())
}

fn sources(target: Option<TargetBinding>, request: &Request) -> Result<Backends, String> {
    if request.demo {
        return Ok(fakes::backends(None).0);
    }
    #[cfg(windows)]
    return freefall_windows::win::backends(target, request.mode == Mode::Background);
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("仅支持 Windows".into())
    }
}

pub fn run(
    profile: Profile,
    request: Request,
    control: Control,
    emit: impl Fn(Value) -> Result<(), String>,
) -> Result<(), String> {
    request.validate(&profile)?;
    let drive = request.mode == Mode::Drive;
    let note = |text: &str| emit(json!({"kind":"step","text":text}));
    note("正在启动本地服务")?;
    let addr = TcpListener::bind("127.0.0.1:0")
        .and_then(|s| s.local_addr())
        .map_err(|_| "无法分配本地端口")?;
    let secret = owner::random_hex()?;
    let mut cmd = profile.command("serve")?;
    if !request.steps.is_empty() {
        cmd.env("FREEFALL_DESKTOP_WORKFLOW", "1");
    }
    cmd.arg(addr.port().to_string()).env(owner::TOKEN_ENV, &secret);
    let _brain = StartedBrain::start(cmd, addr, Duration::from_secs(25))
        .map_err(|_| "内置服务启动失败，请检查安装文件和 Windows 应用控制记录。")?;
    control.check()?;
    let mut cfg = ClientConfig::new(CLIENT_NAME);
    cfg.owner_token = Some(secret);
    cfg.mode = request.mode;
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
    let mut monitor = if request.demo {
        None
    } else {
        Some(monitor(request.mode)?)
    };
    let ask = |id: &str,
               message: String,
               seconds: f64,
               share: bool,
               expired: &mut dyn FnMut() -> Result<bool, String>|
     -> Result<bool, String> {
        let until = Instant::now() + Duration::from_secs_f64(seconds.clamp(0., 30.));
        emit(json!({"kind":"confirm","id":id,"text":message,"seconds":seconds.clamp(0.,30.),"share":share}))?;
        let allow = loop {
            control.check()?;
            if Instant::now() >= until || expired()? {
                break false;
            }
            match control.replies.recv_timeout(Duration::from_millis(50)) {
                Ok((reply, answer)) if reply == id => break answer && Instant::now() < until,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break false,
                _ => {}
            }
        };
        emit(json!({"kind":"dismiss"}))?;
        control.check()?;
        Ok(allow && !expired()?)
    };
    if !request.demo {
        let scope = target
            .as_ref()
            .map(|a| {
                format!(
                    "{}（进程 {}，所选窗口「{}」）在目标显示器上的所有可见窗口及控件文本",
                    a.name, a.binding.pid, a.title
                )
            })
            .unwrap_or_else(|| "整个主显示器上的画面".into());
        let action = match request.mode {
            Mode::Drive => "前台执行会使用真实键鼠。接管后暂停，连按两次 Esc 停止。",
            Mode::Background => "后台执行会实际操作应用，不支持 Ctrl 等组合快捷键。",
            _ => "仅预览步骤，不向应用发送任何点击或按键。",
        };
        let grant = if request.steps.is_empty() {
            String::new()
        } else {
            format!(
                "将执行「{}」中待处理的 {} 步。每步额外调用模型核对新画面，可能产生费用。",
                request.text,
                request.steps.len()
            )
        };
        let message = format!(
            "{grant}{action}将任务内容和{scope}交给 {}（{}）。任务结束即停止共享。",
            profile.spec(),
            profile.url
        );
        let mut arbiter = InputArbiter::new();
        if !ask(&owner::random_hex()?, message, 30., true, &mut || {
            if let Some(read) = monitor.as_mut()
                && read()
                    .into_iter()
                    .any(|e| arbiter.observe(e, false) == Decision::KillAll)
            {
                return Err("已停止".into());
            }
            Ok(false)
        })? {
            return Err("已取消共享，未发送画面".into());
        }
    }
    // The server requires consent in session.create. Do not connect or grant
    // drive until the local prompt for this exact task has been accepted.
    let foreground = if drive {
        let window = foreground::Target::from_app(target.as_ref().ok_or("未选择目标应用")?);
        window.activate()?;
        cfg.drive_consent = true;
        note("目标窗口已激活，前台执行中")?;
        Some(window)
    } else {
        None
    };
    let watch = if drive {
        Some(Rc::new(Watch::new(
            monitor.take().ok_or("无法监听键鼠")?,
            control.cancel.clone(),
            control.manual.clone(),
        )))
    } else {
        None
    };
    // Each attempt owns its connection, frame mappings, pending prompts,
    // command queue and capture streams. Drop all of them before pausing.
    let mut execute = |task: &str,
                       resumed: bool,
                       remaining: Duration,
                       history: &mut std::collections::VecDeque<String>|
     -> Result<String, String> {
        let started = Instant::now();
        let mut cfg = cfg.clone();
        let backends = sources(target.as_ref().map(|a| a.binding), &request)?;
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
        if let Some(monitor) = monitor.take() {
            client.set_user_monitor(monitor);
        }
        if let (Some(window), Some(watch)) = (foreground, watch.clone()) {
            client.set_input_guard(move |line| {
                watch.check_target(window)?;
                foreground::allowed(line)
            });
        }
        client.enable_dialogs(control.cancel.clone());
        let info = client.start(Duration::from_secs(5))?;
        if info.provider.as_deref() != Some(&profile.spec())
            || info.decider.as_deref() != Some("local")
            || info.stt.as_deref() != Some("off")
        {
            return Err("服务配置与所选模型不一致，未共享屏幕。".into());
        }
        if !resumed {
            note("本地服务已验证")?;
        }
        let poll = |c: &mut Client<WsTransport>| -> Result<(), String> {
            if let (Some(window), Some(watch)) = (foreground, watch.as_ref()) {
                watch.check_target(window)?;
            }
            c.poll_user()?;
            if c.stopped() {
                return Err("已停止".into());
            }
            control.check()
        };
        poll(&mut client)?;

        if !client.capture_once()? {
            poll(&mut client)?;
            return Err("无法捕获目标，请确保应用窗口可见。".into());
        }
        poll(&mut client)?;
        client.send_text(task)?;
        note(if request.demo {
            "已载入演示画面，未读取真实桌面"
        } else if resumed {
            "已获取新画面，正在重新规划剩余步骤"
        } else {
            "已提交任务，正在分析画面"
        })?;
        let mut last_frame = Instant::now();
        let mut lines = std::collections::HashMap::new();
        let mut task_id = None;
        while started.elapsed() < remaining {
            poll(&mut client)?;
            let event = client.pump(Duration::from_millis(75))?;
            if let Some(BrainEvent::Commands(ref cmds)) = event {
                for cmd in &cmds.cmds {
                    lines.insert(cmd.cmd_id.clone(), cmd.line.clone());
                }
            }
            for result in client.results.drain(..) {
                let action = lines.remove(&result.cmd_id).unwrap_or(result.cmd_id);
                let via = result.observed.as_ref().and_then(|v| v["via"].as_str());
                if let (Some(window), Some(watch)) = (foreground, &watch) {
                    if result.ok && via.is_some_and(|v| v != "noop") {
                        if history.len() == 12 {
                            history.pop_front();
                        }
                        // Never re-label arbitrary model-generated text as user instructions.
                        let summary = if action.starts_with("press ")
                            && action.chars().all(|c| c.is_ascii_alphanumeric() || " +#".contains(c))
                        {
                            action.as_str()
                        } else {
                            action.split_whitespace().next().unwrap_or("input")
                        };
                        history.push_back(summary.chars().take(48).collect::<String>());
                    }
                    if !result.ok {
                        if result.error.as_deref().is_some_and(|e| {
                            e.contains("user input while typing") || e.contains("while typing") && e.contains("window")
                        }) {
                            watch.pause("输入被接管，可能已输入部分文字");
                        }
                        watch.check_target(window)?;
                    }
                }
                let error = result.error.as_deref().map(explain);
                emit(json!({"kind":"action","text":action,"ok":result.ok,"error":error,"via":via}))?;
                if drive && let Some(why) = error {
                    return Err(format!("前台执行已停止：{why}"));
                }
            }
            poll(&mut client)?;
            match event {
                Some(BrainEvent::ConfirmRequest(r)) => {
                    let yes = ask(&r.confirm_id, r.summary, r.countdown_s, false, &mut || {
                        if let Some(watch) = &watch {
                            watch.poll(false)?;
                        } else {
                            poll(&mut client)?;
                        }
                        Ok(client.dialog_expired())
                    })?;
                    if let Some(window) = foreground {
                        if !yes {
                            client.reply_dialog(&r.confirm_id, false)?;
                            return Err("已拒绝该操作，前台执行已停止".into());
                        }
                        if window.activate().is_err() {
                            if let Some(watch) = &watch {
                                watch.pause("无法恢复目标窗口焦点");
                            }
                            return Err("无法恢复目标窗口焦点".into());
                        }
                        poll(&mut client)?;
                    }
                    let approved = client.reply_dialog(&r.confirm_id, yes)?;
                    if drive && !approved {
                        return Err("确认已超时，前台执行已停止".into());
                    }
                    note(if approved {
                        "已允许本次操作"
                    } else {
                        "已拒绝本次操作"
                    })?;
                }
                Some(BrainEvent::Say(s)) => emit(json!({"kind":"say","text":s.text}))?,
                Some(BrainEvent::Error(e)) => {
                    if !request.steps.is_empty() {
                        let why = match e.code.as_str() {
                            "needs_input" => Some("请按上方问题补充当前步骤，再继续执行。"),
                            "unverified" => Some("画面无法确认当前步骤已完成。请先核对结果，再决定重试或跳过。"),
                            "timeout" | "max_turns" => {
                                Some("当前步骤已达到时间或轮次上限。请核对结果后拆分步骤或继续。")
                            }
                            "stuck" => Some("当前步骤重复操作但没有进展，请检查窗口或调整步骤。"),
                            _ => None,
                        };
                        if let Some(why) = why {
                            return Err(why.into());
                        }
                    }
                    return Err(format!("{} · {}", e.code, e.message));
                }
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
                        return Ok(t
                            .notes
                            .last()
                            .or_else(|| client.said.last())
                            .cloned()
                            .unwrap_or_default());
                    }
                }
                _ => {}
            }
            if last_frame.elapsed() >= Duration::from_secs(1) {
                if !client.capture_once()? {
                    poll(&mut client)?;
                    return Err("目标不可见或进程已变化，已停止共享。".into());
                }
                last_frame = Instant::now();
            }
        }
        Err("任务超过三分钟，已停止".into())
    };
    let mut run_step = |original: &str| -> Result<String, String> {
        let mut remaining = Duration::from_secs(180);
        let mut history = std::collections::VecDeque::new();
        let mut task = original.to_owned();
        loop {
            let started = Instant::now();
            let outcome = execute(&task, task != original, remaining, &mut history);
            control.check()?;
            let (Some(window), Some(watch)) = (foreground, watch.as_ref()) else {
                return outcome;
            };
            let Some(mut reason) = watch.reason.get() else {
                return outcome;
            };
            remaining = remaining.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Err("任务超过三分钟，已停止".into());
            }
            loop {
                if !window.bound() {
                    return Err("所选窗口已关闭，请重新选择应用".into());
                }
                let id = owner::random_hex()?;
                emit(json!({"kind":"paused","id":id,"text":reason}))?;
                loop {
                    watch.poll(false)?;
                    match control.replies.recv_timeout(Duration::from_millis(50)) {
                        Ok((reply, true)) if reply == id => break,
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Err("已停止".into()),
                        _ => {}
                    }
                }
                watch.poll(false)?;
                if window.activate().is_ok() {
                    break;
                }
                reason = "无法激活目标，请先还原原窗口再继续";
            }
            control.check()?;
            watch.reason.set(None);
            emit(json!({"kind":"resumed"}))?;
            task = format!(
                "{}\n[继续上次任务] 用户刚接管过窗口。请根据当前最新画面，仅完成剩余部分。先检查是否已完成或有部分文字，切勿重复提交或重放已完成的操作。不确定时先询问。最近已发送操作类型（仅记录）：{}",
                original,
                history.iter().cloned().collect::<Vec<_>>().join(", ")
            );
        }
    };
    if request.steps.is_empty() {
        run_step(&request.text).map(|_| ())
    } else {
        crate::workflow::sequence(&request.steps, &control, &emit, run_step)
    }
}

fn explain(error: &str) -> &str {
    if error.contains("shortcuts with modifiers") {
        "后台不支持组合键，请改用前台执行"
    } else if error.contains("off_target_window") {
        "目标窗口未在前台或被遮挡，请检查目标窗口"
    } else if error.contains("interrupted by the user") {
        "检测到用户接管，已中断操作"
    } else {
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_foreground_for_demo_or_screen() {
        let request = Request {
            text: "test".into(),
            steps: vec![],
            mode: Mode::Drive,
            demo: true,
            target: Some("app".into()),
        };
        assert!(request.validate(&Profile::demo()).is_err());
        let mut real = Profile::demo();
        real.vendor = "openai".into();
        let mut request = Request { demo: false, ..request };
        assert!(request.validate(&real).is_ok());
        request.target = None;
        assert!(request.validate(&real).is_err());
        request.mode = Mode::Background;
        assert!(request.validate(&real).is_err());
        request.mode = Mode::DryRun;
        assert!(request.validate(&real).is_ok());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires the isolated Chrome runner and bundled Python"]
    fn chrome_submits_chinese_query() {
        use std::sync::{Mutex, mpsc::channel};
        assert_eq!(std::env::var("RUNNER_ENVIRONMENT").as_deref(), Ok("github-hosted"));
        let pid = std::env::var("FREEFALL_TEST_CHROME_PID")
            .unwrap()
            .parse::<u32>()
            .unwrap();
        let base = std::env::var("FREEFALL_TEST_PLANNER").unwrap();
        let port = base.strip_prefix("http://127.0.0.1:").unwrap().parse::<u16>().unwrap();
        let target = apps()
            .into_iter()
            .find(|a| {
                a.binding.pid == pid
                    && a.name.eq_ignore_ascii_case("chrome.exe")
                    && a.title.contains("Freefall browser test")
            })
            .expect("isolated Chrome window");
        let model: Profile = serde_json::from_value(json!({
            "vendor":"openai-compatible", "url":format!("http://127.0.0.1:{port}/v1"), "model":"browser-test"
        }))
        .unwrap();
        let request = Request {
            text: "Chrome workflow".into(),
            steps: vec![
                "Open the browser test in a new tab and enter the Chinese query".into(),
                "Verify the title of the local results page".into(),
            ],
            mode: Mode::Drive,
            demo: false,
            target: Some(target.id),
        };
        let (tx, replies) = channel();
        let count = Mutex::new(0);
        let pauses = Mutex::new(0);
        let resumes = Mutex::new(0);
        let saved = Mutex::new(Vec::new());
        run(
            model,
            request,
            Control {
                manual: Default::default(),
                cancel: Default::default(),
                replies,
            },
            |event| {
                println!("Chrome fixture: {event}");
                if event["kind"] == "checkpoint" {
                    saved.lock().unwrap().push(event["index"].as_u64().unwrap());
                    tx.send((event["id"].as_str().unwrap().to_owned(), true)).unwrap();
                }
                if event["kind"] == "paused" {
                    assert_eq!(event["text"], "检测到鼠标大幅移动");
                    assert_eq!(*count.lock().unwrap(), 3);
                    *pauses.lock().unwrap() += 1;
                    std::thread::sleep(Duration::from_millis(250));
                    tx.send((event["id"].as_str().unwrap().to_owned(), true)).unwrap();
                }
                if event["kind"] == "resumed" {
                    *resumes.lock().unwrap() += 1;
                }
                if event["kind"] == "confirm" {
                    tx.send((event["id"].as_str().unwrap().to_owned(), true)).unwrap();
                }
                if event["kind"] == "action" && event["via"] == "hid-events" && event["ok"] == true {
                    *count.lock().unwrap() += 1;
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(saved.into_inner().unwrap(), vec![0, 1]);
        assert_eq!(pauses.into_inner().unwrap(), 1);
        assert_eq!(resumes.into_inner().unwrap(), 1);
        assert_eq!(count.into_inner().unwrap(), 3);
    }
}
