use windows::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{
            Registry::*,
            SystemInformation::GetTickCount,
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetLastInputInfo, RegisterHotKey,
                UnregisterHotKey, LASTINPUTINFO, MOD_ALT, MOD_CONTROL, VK_ESCAPE, VK_LBUTTON,
                VK_RBUTTON,
            },
            WindowsAndMessaging::*,
        },
    },
};

const VK_Q: u32 = 0x51;
pub const HOTKEY_EXIT_ID: i32 = 1001;
const RUN_SUBKEY: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const APP_REG_NAME: windows::core::PCWSTR = w!("DigitalClockWidget");

pub fn get_idle_time_ms() -> u64 {
    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if !GetLastInputInfo(&mut lii).as_bool() {
            return 0;
        }
        let current_tick = GetTickCount();
        current_tick.wrapping_sub(lii.dwTime) as u64
    }
}

/// Устанавливает прозрачность окна (0.0 — полностью прозрачно, 1.0 — непрозрачно).
/// Также делает окно сквозным для кликов (WS_EX_TRANSPARENT), когда click_through = true.
pub fn set_window_opacity(hwnd: HWND, alpha: f32, click_through: bool) {
    unsafe {
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let mut target_style = ex_style | WS_EX_LAYERED.0 as i32;
        if click_through {
            target_style |= WS_EX_TRANSPARENT.0 as i32;
        } else {
            target_style &= !(WS_EX_TRANSPARENT.0 as i32);
        }
        if ex_style != target_style {
            SetWindowLongW(hwnd, GWL_EXSTYLE, target_style);
        }
        let byte_alpha = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), byte_alpha, LWA_ALPHA);
    }
}

/// Переключает слой окна без захвата фокуса:
/// on_top = true  -> поверх всех окон (HWND_TOPMOST)
/// on_top = false -> на уровень рабочего стола (HWND_BOTTOM)
pub fn set_window_on_top(hwnd: HWND, on_top: bool) {
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if on_top {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
        } else {
            let _ = SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            let _ = SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags);
        }
    }
}

/// Проверяет, перекрыта ли область часов каким-либо чужим окном (5 точек: центр и углы).
pub fn is_clock_obscured(own_hwnd: HWND, rect: RECT) -> bool {
    unsafe {
        let margin = 8;
        let points = [
            POINT {
                x: (rect.left + rect.right) / 2,
                y: (rect.top + rect.bottom) / 2,
            },
            POINT {
                x: rect.left + margin,
                y: rect.top + margin,
            },
            POINT {
                x: rect.right - margin,
                y: rect.top + margin,
            },
            POINT {
                x: rect.left + margin,
                y: rect.bottom - margin,
            },
            POINT {
                x: rect.right - margin,
                y: rect.bottom - margin,
            },
        ];

        for pt in points {
            let hwnd_at_point = WindowFromPoint(pt);
            if hwnd_at_point.0.is_null() {
                continue;
            }
            let root_hwnd = GetAncestor(hwnd_at_point, GA_ROOT);
            let target = if root_hwnd.0.is_null() {
                hwnd_at_point
            } else {
                root_hwnd
            };
            if target != own_hwnd && !is_desktop_window(target) {
                return true;
            }
        }
        false
    }
}

fn is_desktop_window(hwnd: HWND) -> bool {
    unsafe {
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf);
        if len <= 0 {
            return false;
        }
        let name = String::from_utf16_lossy(&buf[..len as usize]);
        name == "Progman" || name == "WorkerW" || name == "Shell_TrayWnd"
    }
}

/// Берёт цвет пикселя прямо под курсором (в формате 0xFFRRGGBB).
pub fn get_color_under_cursor() -> Option<u32> {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let hdc = GetDC(None);
        if hdc.0.is_null() {
            return None;
        }
        let colorref = GetPixel(hdc, pt.x, pt.y);
        let _ = ReleaseDC(None, hdc);

        if colorref.0 == CLR_INVALID {
            return None;
        }
        let r = colorref.0 & 0xFF;
        let g = (colorref.0 >> 8) & 0xFF;
        let b = (colorref.0 >> 16) & 0xFF;
        Some(0xFF000000 | (r << 16) | (g << 8) | b)
    }
}

pub fn is_left_mouse_down() -> bool {
    unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 }
}

pub fn is_cancel_eyedropper_down() -> bool {
    unsafe {
        let rmb = (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0;
        let esc = (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0;
        rmb || esc
    }
}

pub fn register_exit_hotkey(hwnd: HWND) -> bool {
    unsafe { RegisterHotKey(hwnd, HOTKEY_EXIT_ID, MOD_CONTROL | MOD_ALT, VK_Q).is_ok() }
}

pub fn unregister_exit_hotkey(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_EXIT_ID);
    }
}

/// Включает или отключает автозапуск приложения напрямую через Win32 Registry API.
pub fn set_auto_start_enabled(enabled: bool) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let status = RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_SET_VALUE, &mut hkey);
        if status.is_err() {
            return false;
        }

        let ok = if enabled {
            match std::env::current_exe() {
                Ok(exe_path) => {
                    let cmd = format!("\"{}\"", exe_path.to_string_lossy());
                    let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                    let bytes = std::slice::from_raw_parts(
                        wide.as_ptr() as *const u8,
                        wide.len() * size_of::<u16>(),
                    );
                    RegSetValueExW(hkey, APP_REG_NAME, 0, REG_SZ, Some(bytes)).is_ok()
                }
                Err(_) => false,
            }
        } else {
            let del_status = RegDeleteValueW(hkey, APP_REG_NAME);
            del_status.is_ok() || del_status == ERROR_FILE_NOT_FOUND
        };

        let _ = RegCloseKey(hkey);
        ok
    }
}
