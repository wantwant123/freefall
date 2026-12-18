//! One monitor survives all plans and pauses for this foreground task.
use freefall_client_core::{
    safety::{Decision, EVENT_TAG, InputArbiter, UserEventKind},
    session::UserMonitor,
};
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub struct Watch {
    monitor: RefCell<UserMonitor>,
    arbiter: RefCell<InputArbiter>,
    cancel: Arc<AtomicBool>,
    manual: Arc<AtomicBool>,
    pub reason: Cell<Option<&'static str>>,
}

impl Watch {
    pub fn new(monitor: UserMonitor, cancel: Arc<AtomicBool>, manual: Arc<AtomicBool>) -> Self {
        Self {
            monitor: RefCell::new(monitor),
            arbiter: RefCell::new(InputArbiter::new()),
            cancel,
            manual,
            reason: Cell::new(None),
        }
    }

    pub fn pause(&self, reason: &'static str) {
        if self.reason.get().is_none() {
            self.reason.set(Some(reason));
        }
    }

    pub fn check_target(&self, window: crate::foreground::Target) -> Result<(), String> {
        if window.verify().is_err() {
            self.pause("所选窗口已失去焦点");
        }
        self.poll(true)
    }

    // During a dialog or pause, drain the user's input without carrying
    // their click on Continue into the next attempt. Esc twice always wins.
    pub fn poll(&self, armed: bool) -> Result<(), String> {
        for event in (self.monitor.borrow_mut())() {
            if self.arbiter.borrow_mut().observe(event, false) == Decision::KillAll {
                self.cancel.store(true, Ordering::Release);
            }
            if !armed || event.tag == EVENT_TAG {
                continue;
            }
            match event.kind {
                UserEventKind::MouseMove => self.pause("检测到鼠标大幅移动"),
                UserEventKind::MouseDown | UserEventKind::Scroll => self.pause("检测到鼠标操作"),
                UserEventKind::KeyDown { .. } => self.pause("检测到键盘输入"),
                _ => {}
            }
        }
        if self.cancel.load(Ordering::Acquire) {
            return Err("已停止".into());
        }
        if self.manual.swap(false, Ordering::AcqRel) && armed {
            self.pause("已手动暂停");
        }
        if armed && let Some(reason) = self.reason.get() {
            return Err(reason.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_client_core::safety::UserEvent;
    use std::rc::Rc;

    #[test]
    fn manual_pause_stays_latched_until_resumed() {
        let watch = Watch::new(Box::new(Vec::new), Default::default(), Default::default());
        watch.manual.store(true, Ordering::Release);
        assert_eq!(watch.poll(true).unwrap_err(), "已手动暂停");
        assert!(watch.poll(true).is_err());
        watch.poll(false).unwrap();
        watch.reason.set(None);
        watch.poll(true).unwrap();
        watch.cancel.store(true, Ordering::Release);
        assert_eq!(watch.poll(false).unwrap_err(), "已停止");
    }

    #[test]
    fn consent_is_not_takeover_and_escape_spans_pause() {
        let queue = Rc::new(RefCell::new(Vec::new()));
        let rx = queue.clone();
        let watch = Watch::new(Box::new(move || rx.take()), Default::default(), Default::default());
        let send = |kind, t, tag| queue.borrow_mut().push(UserEvent { kind, tag, t });
        send(UserEventKind::MouseDown, 0., 0);
        watch.poll(false).unwrap();
        send(UserEventKind::MouseMove, 0.1, EVENT_TAG);
        watch.poll(true).unwrap();
        send(UserEventKind::Scroll, 0.2, 0);
        assert!(watch.poll(true).is_err());
        watch.reason.set(None);
        send(UserEventKind::KeyDown { escape: true }, 1., 0);
        assert!(watch.poll(true).is_err());
        send(UserEventKind::KeyDown { escape: true }, 1.4, 0);
        assert_eq!(watch.poll(false).unwrap_err(), "已停止");
        assert!(watch.cancel.load(Ordering::Acquire));
    }
}
