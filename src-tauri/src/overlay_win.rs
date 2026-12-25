use crate::models::OverlayRect;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, PhysicalPosition};

#[derive(Clone)]
pub struct OverlayController {
    pub enabled: Arc<AtomicBool>,
    pub click_through: Arc<AtomicBool>,
    pub guard_enabled: Arc<AtomicBool>,
    pub guard_interval_ms: Arc<AtomicU64>,
    pub interactive_rect: Arc<Mutex<OverlayRect>>,
    #[cfg(target_os = "windows")]
    hwnd_raw: Arc<std::sync::atomic::AtomicIsize>,
}

impl Default for OverlayController {
    fn default() -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(true)),
            click_through: Arc::new(AtomicBool::new(true)),
            guard_enabled: Arc::new(AtomicBool::new(true)),
            guard_interval_ms: Arc::new(AtomicU64::new(1500)),
            interactive_rect: Arc::new(Mutex::new(OverlayRect {
                x: 110.0,
                y: 8.0,
                width: 300.0,
                height: 40.0,
                scale: 1.0,
            })),
            #[cfg(target_os = "windows")]
            hwnd_raw: Arc::new(std::sync::atomic::AtomicIsize::new(0)),
        }
    }
}

impl OverlayController {
    pub fn set_interactive_rect(&self, rect: OverlayRect) {
        if let Ok(mut guard) = self.interactive_rect.lock() {
            *guard = rect;
        }
    }

    pub fn update_config(
        &self,
        app: &AppHandle,
        enabled: bool,
        click_through: bool,
        guard_enabled: bool,
        guard_ms: u64,
    ) {
        self.enabled.store(enabled, Ordering::Relaxed);
        self.click_through.store(click_through, Ordering::Relaxed);
        self.guard_enabled.store(guard_enabled, Ordering::Relaxed);
        self.guard_interval_ms
            .store(guard_ms.clamp(400, 10_000), Ordering::Relaxed);

        if let Some(win) = app.get_webview_window("overlay") {
            if enabled {
                let _ = position_overlay_top_center(&win);
                let _ = win.show();
                #[cfg(target_os = "windows")]
                {
                    let h = self.hwnd_raw.load(Ordering::Relaxed);
                    if h != 0 {
                        win32::enforce_topmost(h);
                    }
                }
            } else {
                let _ = win.hide();
            }
        }
    }

    pub fn init_overlay(&self, app: &AppHandle) {
        let Some(win) = app.get_webview_window("overlay") else {
            return;
        };
        let _ = position_overlay_top_center(&win);

        #[cfg(target_os = "windows")]
        {
            if let Ok(hwnd) = win.hwnd() {
                let raw = hwnd.0 as isize;
                self.hwnd_raw.store(raw, Ordering::Relaxed);
                win32::configure_overlay_styles(raw);
                win32::install_noactivate_subclass(raw);
                win32::start_overlay_loops(self.clone());
            }
        }

        if self.enabled.load(Ordering::Relaxed) {
            let _ = win.show();
        } else {
            let _ = win.hide();
        }
    }
}

pub fn position_overlay_top_center(win: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = win
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| win.current_monitor().ok().flatten());
    if let Some(m) = monitor {
        let mon_pos = m.position();
        let mon_size = m.size();
        let win_size = win.outer_size().unwrap_or(tauri::PhysicalSize {
            width: 520,
            height: 148,
        });
        let x = mon_pos.x + (mon_size.width as i32 - win_size.width as i32) / 2;
        let y = mon_pos.y + 4;
        let _ = win.set_position(PhysicalPosition::new(x, y));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
mod win32 {
    use super::OverlayController;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, GetCursorPos, GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW,
        SetWindowPos, GWL_EXSTYLE, GWLP_WNDPROC, HWND_TOPMOST, MA_NOACTIVATE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, WM_MOUSEACTIVATE, WS_EX_APPWINDOW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn noactivate_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_MOUSEACTIVATE {
            return MA_NOACTIVATE as LRESULT;
        }
        let orig = ORIG_WNDPROC.load(Ordering::Relaxed);
        if orig != 0 {
            let proc_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                core::mem::transmute(orig);
            CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam)
        } else {
            0
        }
    }

    pub fn configure_overlay_styles(raw_hwnd: isize) {
        let hwnd = raw_hwnd as HWND;
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let mut desired = current
                | (WS_EX_LAYERED as isize)
                | (WS_EX_TOOLWINDOW as isize)
                | (WS_EX_TOPMOST as isize)
                | (WS_EX_NOACTIVATE as isize)
                | (WS_EX_TRANSPARENT as isize);
            desired &= !(WS_EX_APPWINDOW as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);

            // Disable DWM open/close animations so overlay snaps instantaneously
            let disable_anim: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                &disable_anim as *const _ as *const _,
                core::mem::size_of::<i32>() as u32,
            );

            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn install_noactivate_subclass(raw_hwnd: isize) {
        let hwnd = raw_hwnd as HWND;
        unsafe {
            if ORIG_WNDPROC.load(Ordering::Relaxed) == 0 {
                let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, noactivate_wndproc as *const () as isize);
                ORIG_WNDPROC.store(prev, Ordering::Relaxed);
            }
        }
    }

    pub fn enforce_topmost(raw_hwnd: isize) {
        let hwnd = raw_hwnd as HWND;
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn set_click_through(raw_hwnd: isize, pass_through: bool) {
        let hwnd = raw_hwnd as HWND;
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let has = (current & (WS_EX_TRANSPARENT as isize)) != 0;
            if has == pass_through {
                return;
            }
            let updated = if pass_through {
                current | (WS_EX_TRANSPARENT as isize)
            } else {
                current & !(WS_EX_TRANSPARENT as isize)
            };
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, updated);
        }
    }

    pub fn start_overlay_loops(ctrl: OverlayController) {
        // 1. Dynamic click-through loop (~33ms)
        let ct_ctrl = ctrl.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(33));
                let raw = ct_ctrl.hwnd_raw.load(Ordering::Relaxed);
                if raw == 0 || !ct_ctrl.enabled.load(Ordering::Relaxed) {
                    continue;
                }
                if !ct_ctrl.click_through.load(Ordering::Relaxed) {
                    set_click_through(raw, false);
                    continue;
                }

                let hwnd = raw as HWND;
                let mut pt = POINT { x: 0, y: 0 };
                let mut wr = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                unsafe {
                    if GetCursorPos(&mut pt) == 0 || GetWindowRect(hwnd, &mut wr) == 0 {
                        continue;
                    }
                }

                let rect_opt = ct_ctrl.interactive_rect.lock().ok().map(|r| r.clone());
                if let Some(r) = rect_opt {
                    let scale = if r.scale > 0.25 { r.scale } else { 1.0 };
                    let pad = 6.0 * scale;
                    let left = wr.left as f64 + r.x * scale - pad;
                    let top = wr.top as f64 + r.y * scale - pad;
                    let right = left + r.width * scale + pad * 2.0;
                    let bottom = top + r.height * scale + pad * 2.0;

                    let inside = (pt.x as f64) >= left
                        && (pt.x as f64) <= right
                        && (pt.y as f64) >= top
                        && (pt.y as f64) <= bottom;
                    // When cursor is inside the Dynamic Island capsule, disable pass-through so buttons work;
                    // outside the capsule, enable WS_EX_TRANSPARENT so clicks fall straight through to games/apps.
                    set_click_through(raw, !inside);
                }
            }
        });

        // 2. Topmost Guard loop (re-asserts HWND_TOPMOST on configurable interval)
        std::thread::spawn(move || {
            loop {
                let wait_ms = ctrl.guard_interval_ms.load(Ordering::Relaxed).clamp(400, 10_000);
                std::thread::sleep(Duration::from_millis(wait_ms));
                let raw = ctrl.hwnd_raw.load(Ordering::Relaxed);
                if raw == 0
                    || !ctrl.enabled.load(Ordering::Relaxed)
                    || !ctrl.guard_enabled.load(Ordering::Relaxed)
                {
                    continue;
                }
                enforce_topmost(raw);
            }
        });
    }
}
