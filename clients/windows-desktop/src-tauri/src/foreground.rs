//! A foreground grant is for one selected window, for one task only.
use crate::session::App;
use freefall_client_core::lines::Line;

#[derive(Clone, Copy)]
pub struct Target {
    #[cfg(windows)]
    binding: freefall_client_core::privacy::TargetBinding,
    #[cfg(windows)]
    hwnd: isize,
}

impl Target {
    pub fn from_app(_app: &App) -> Self {
        Self {
            #[cfg(windows)]
            binding: _app.binding,
            #[cfg(windows)]
            hwnd: _app.hwnd,
        }
    }

    pub fn check(self, line: &Line) -> Result<(), String> {
        self.verify()?;
        allowed(line)
    }

    #[cfg(not(windows))]
    pub fn verify(self) -> Result<(), String> {
        Err("仅支持 Windows".into())
    }

    #[cfg(not(windows))]
    pub fn activate(self) -> Result<(), String> {
        self.verify()
    }
}

// No persistent key holds or system/window switching shortcuts. Keep ordinary
// in-app commands like Ctrl+T, Ctrl+L and Ctrl+A available in foreground.
fn allowed(line: &Line) -> Result<(), String> {
    match line {
        Line::Hold { .. } => Err("前台执行不支持持续按键".into()),
        Line::Press { keys }
            if keys.iter().any(|key| {
                matches!(
                    key.to_ascii_lowercase().as_str(),
                    "win"
                        | "cmd"
                        | "rightcmd"
                        | "alt"
                        | "option"
                        | "rightoption"
                        | "mute"
                        | "volumedown"
                        | "volumeup"
                        | "capslock"
                ) || keys.len() > 1
                    && matches!(
                        key.to_ascii_lowercase().as_str(),
                        "escape" | "esc" | "space" | "delete" | "forwarddelete"
                    )
            }) =>
        {
            Err("不允许使用系统快捷键或切换应用".into())
        }
        _ => Ok(()),
    }
}

#[cfg(windows)]
mod windows {
    use super::Target;
    use freefall_windows::win::probe;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

    impl Target {
        fn bound(self) -> bool {
            probe::pid_of(probe::hwnd(self.hwnd)) == self.binding.pid
                && probe::start_time(self.binding.pid) == Some(self.binding.start_time)
        }

        pub fn verify(self) -> Result<(), String> {
            // SAFETY: read only, never dereference the OS handle.
            if self.bound() && unsafe { GetForegroundWindow() } as isize == self.hwnd {
                Ok(())
            } else {
                Err("所选窗口已关闭或失去焦点，请重新选择并保持该窗口在前台".into())
            }
        }

        pub fn activate(self) -> Result<(), String> {
            if self.verify().is_ok() {
                return Ok(());
            }
            // Only hand focus from Freefall's own consent prompt to the target.
            // If another app has taken focus, don't take it back.
            let front = unsafe { GetForegroundWindow() } as isize;
            if !self.bound() || probe::pid_of(probe::hwnd(front)) != std::process::id() {
                return Err("无法从确认窗口切换到所选应用，请检查应用后重试".into());
            }
            // SAFETY: revalidated handle. Respect Windows' foreground lock.
            unsafe { SetForegroundWindow(self.hwnd as _) };
            for _ in 0..20 {
                if self.verify().is_ok() {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            self.verify()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_client_core::lines::parse;
    #[test]
    fn browser_input_but_no_desktop_switches() {
        for command in ["press ctrl+t", "press ctrl+l", "type \"成都今天天气\"", "press return"] {
            assert!(allowed(&parse(command).unwrap()).is_ok(), "{command}");
        }
        for command in ["press win+r", "press alt+tab", "hold control", "press ctrl+esc"] {
            assert!(allowed(&parse(command).unwrap()).is_err(), "{command}");
        }
    }
}
