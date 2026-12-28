#![windows_subsystem = "windows"]

mod model;
mod ui;
mod win32;

use std::f64::consts::PI;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            SystemInformation::GetLocalTime,
            Threading::CreateMutexW,
        },
        UI::{
            HiDpi::{
                GetDpiForWindow, SetProcessDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
};

use model::clock_settings::ClockSettings;
use ui::clock_canvas::{calc_clock_width, render_clock_layered};
use ui::settings_window::{
    open_settings_window, WM_SETTINGS_CHANGED, WM_SETTINGS_QUIT_APP, WM_SETTINGS_RESET_POS,
    WM_SETTINGS_TEST_DIM, WM_SETTINGS_TEST_REVEAL,
};
use win32::windows_idle_detector::{
    get_idle_time_ms, is_clock_obscured, register_exit_hotkey, set_window_on_top,
    set_window_opacity, unregister_exit_hotkey, HOTKEY_EXIT_ID,
};

const WM_TRAYICON: u32 = WM_USER + 1;
const ID_TRAY_SETTINGS: usize = 1001;
const ID_TRAY_RESET_POS: usize = 1002;
const ID_TRAY_EXIT: usize = 1003;

const TIMER_MAIN: usize = 1;
const TIMER_FAST_MS: u32 = 50;  // 20 FPS для плавной анимации (fade-in / fade-out / test)
const TIMER_IDLE_MS: u32 = 500; // 2 FPS для мигания двоеточия в простое

struct AppState {
    settings: ClockSettings,
    dim_hwnd: HWND,
    nid: NOTIFYICONDATAW,
    taskbar_created_msg: u32,

    is_clock_revealed: bool,
    should_fade_in_reveal: bool,
    clock_alpha: f32,

    is_screen_dimming: bool,
    dim_alpha: f32,

    pixel_shift_x: i32,
    pixel_shift_y: i32,

    test_mode: i32,

    is_dragging: bool,
    drag_start_mouse_x: i32,
    drag_start_mouse_y: i32,
    drag_start_win_x: i32,
    drag_start_win_y: i32,
    timer_interval_ms: u32,
}

/// Проверяет, запущено ли полноэкранное приложение (видео в VLC, браузер F11, игра, презентация)
unsafe fn is_fullscreen_busy(clock_hwnd: HWND, dim_hwnd: HWND) -> bool {
    // 1. Системная проверка (ловит эксклюзивный Direct3D и режим презентации)
    if let Ok(state) = SHQueryUserNotificationState() {
        if state == QUNS_BUSY
            || state == QUNS_RUNNING_D3D_FULL_SCREEN
            || state == QUNS_PRESENTATION_MODE
        {
            return true;
        }
    }

    // 2. Проверка активного окна (ловит безрамочный fullscreen: VLC, YouTube, F11 в браузере)
    let fg = GetForegroundWindow();
    if fg.0.is_null() || fg == clock_hwnd || fg == dim_hwnd {
        return false;
    }

    // Игнорируем рабочий стол и панель задач
    let mut class_buf = [0u16; 64];
    let len = GetClassNameW(fg, &mut class_buf);
    if len > 0 {
        let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
        if matches!(
            class_name.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
    }

    let mut fg_rect = RECT::default();
    if GetWindowRect(fg, &mut fg_rect).is_err() {
        return false;
    }

    let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut mi).as_bool() {
        let mon = mi.rcMonitor;
        return fg_rect.left <= mon.left
            && fg_rect.top <= mon.top
            && fg_rect.right >= mon.right
            && fg_rect.bottom >= mon.bottom;
    }

    false
}

/// Возвращает прямоугольник всего виртуального рабочего стола (все подключённые мониторы)
unsafe fn get_virtual_screen_rect() -> (i32, i32, i32, i32) {
    let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    (x, y, w, h)
}

/// Переводит высоту из dp в физические пиксели с учётом DPI текущего монитора окна
unsafe fn get_scaled_height_px(hwnd: HWND, height_dp: f32) -> i32 {
    let dpi = GetDpiForWindow(hwnd);
    let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
    (height_dp * scale).round() as i32
}

unsafe fn redraw_clock(hwnd: HWND, state: &AppState) {
    let st = GetLocalTime();
    let colon_visible = st.wMilliseconds < 500;
    let h = get_scaled_height_px(hwnd, state.settings.clock_height_dp);
    let w = calc_clock_width(h);
    render_clock_layered(
        hwnd,
        w,
        h,
        st.wHour as u32,
        st.wMinute as u32,
        colon_visible,
        state.settings.rgb(),
        state.clock_alpha,
    );
}

fn main() -> Result<()> {
    unsafe {
        // Защита от запуска второго экземпляра (Single Instance)
        let mutex = CreateMutexW(None, true, w!("Local\\DigitalClockWin32_Mutex"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            return Ok(());
        }

        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?;
        let settings = ClockSettings::load();

        // 1. Окно затемнения экрана (на весь виртуальный рабочий стол)
        let dim_class = w!("DigitalClockDimmerClass");
        let wc_dim = WNDCLASSW {
            lpfnWndProc: Some(dim_wndproc),
            hInstance: instance.into(),
            lpszClassName: dim_class,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        RegisterClassW(&wc_dim);

        let (vx, vy, vw, vh) = get_virtual_screen_rect();
        let dim_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            dim_class,
            w!("Digital Clock Dimmer"),
            WS_POPUP,
            vx,
            vy,
            vw,
            vh,
            None,
            None,
            instance,
            None,
        )?;

        // 2. Главное окно часов
        let clock_class = w!("DigitalClockRustClass");
        let wc_clock = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: clock_class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH(std::ptr::null_mut()),
            ..Default::default()
        };
        RegisterClassW(&wc_clock);

        let win_h = settings.clock_height_dp.round() as i32;
        let win_w = calc_clock_width(win_h);

        let taskbar_created_msg = RegisterWindowMessageW(w!("TaskbarCreated"));

        let state = Box::new(AppState {
            settings: settings.clone(),
            dim_hwnd,
            nid: NOTIFYICONDATAW::default(),
            timer_interval_ms: TIMER_IDLE_MS,
            taskbar_created_msg,
            is_clock_revealed: false,
            should_fade_in_reveal: true,
            clock_alpha: 1.0,
            is_screen_dimming: false,
            dim_alpha: 0.0,
            pixel_shift_x: 0,
            pixel_shift_y: 0,
            test_mode: 0,
            is_dragging: false,
            drag_start_mouse_x: 0,
            drag_start_mouse_y: 0,
            drag_start_win_x: 0,
            drag_start_win_y: 0,
        });

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            clock_class,
            w!("Digital Clock Widget"),
            WS_POPUP | WS_VISIBLE,
            settings.pos_x,
            settings.pos_y,
            win_w,
            win_h,
            None,
            None,
            instance,
            Some(Box::into_raw(state).cast()),
        )?;

        // Иконка в трее
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: LoadIconW(instance, PCWSTR(1 as *const u16))
                .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap()),
            ..Default::default()
        };
        let tip: Vec<u16> = "Digital Clock Widget (Right-click - Settings, Ctrl+Alt+Q - Exit)"
            .encode_utf16()
            .collect();
        let len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..len].copy_from_slice(&tip[..len]);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);

        // Сохраняем nid в AppState, проверяем попадание в экран и делаем первичную отрисовку
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
        if !ptr.is_null() {
            let state = &mut *ptr;
            state.nid = nid;
            ensure_clock_on_screen(hwnd, state);
            apply_window_size_and_pos(hwnd, state);
            redraw_clock(hwnd, state);
        }

        set_window_on_top(hwnd, false);
        let _ = register_exit_hotkey(hwnd);
        let _ = SetTimer(hwnd, TIMER_MAIN, TIMER_IDLE_MS, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = KillTimer(hwnd, TIMER_MAIN);
        unregister_exit_hotkey(hwnd);
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        let _ = DestroyWindow(dim_hwnd);
        let _ = CloseHandle(mutex);
    }
    Ok(())
}

extern "system" fn dim_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe fn apply_window_size_and_pos(hwnd: HWND, state: &AppState) {
    let h = get_scaled_height_px(hwnd, state.settings.clock_height_dp);
    let w = calc_clock_width(h);
    let target_x = state.settings.pos_x + state.pixel_shift_x;
    let target_y = state.settings.pos_y + state.pixel_shift_y;
    let _ = SetWindowPos(
        hwnd,
        None,
        target_x,
        target_y,
        w,
        h,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

/// Если часы оказались за пределами всех подключённых мониторов, возвращает их на основной экран
unsafe fn ensure_clock_on_screen(hwnd: HWND, state: &mut AppState) {
    let h = get_scaled_height_px(hwnd, state.settings.clock_height_dp);
    let w = calc_clock_width(h);
    let rc = RECT {
        left: state.settings.pos_x,
        top: state.settings.pos_y,
        right: state.settings.pos_x + w,
        bottom: state.settings.pos_y + h,
    };
    let mon = MonitorFromRect(&rc, MONITOR_DEFAULTTONULL);
    if mon.0.is_null() {
        state.settings.pos_x = 120;
        state.settings.pos_y = 120;
        state.settings.save();
        apply_window_size_and_pos(hwnd, state);
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        // Восстанавливаем иконку в трее, если explorer.exe был перезапущен
        let ptr_check = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AppState;
        if !ptr_check.is_null() {
            let state = &*ptr_check;
            if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
                let _ = Shell_NotifyIconW(NIM_ADD, &state.nid);
                return LRESULT(0);
            }
        }

        match msg {
            WM_NCCREATE => {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
                LRESULT(1)
            }
            WM_DPICHANGED => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &*ptr;
                    apply_window_size_and_pos(hwnd, state);
                    redraw_clock(hwnd, state);
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    ensure_clock_on_screen(hwnd, state);
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 != TIMER_MAIN {
                    return LRESULT(0);
                }
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if ptr.is_null() {
                    return LRESULT(0);
                }
                let state = &mut *ptr;

                let reveal_enabled = state.settings.clock_reveal_delay_min > 0;
                let dim_enabled = state.settings.screen_dim_delay_min > 0;

                let reveal_threshold_ms = match state.test_mode {
                    1 => 3_000u64,
                    2 => 1_000u64,
                    _ if reveal_enabled => state.settings.clock_reveal_delay_min as u64 * 60_000,
                    _ => u64::MAX,
                };

                let dim_threshold_ms = match state.test_mode {
                    2 => 3_000u64,
                    _ if dim_enabled => {
                        let base_ms = if reveal_enabled { reveal_threshold_ms } else { 0 };
                        base_ms + state.settings.screen_dim_delay_min as u64 * 60_000
                    }
                    _ => u64::MAX,
                };

                let fade_duration_ms = state.settings.fade_duration_sec as u64 * 1_000;

                let idle_ms = get_idle_time_ms();

                if state.test_mode != 0
                    && idle_ms < 400
                    && (state.is_clock_revealed || state.is_screen_dimming)
                {
                    state.test_mode = 0;
                }

                let prev_revealed = state.is_clock_revealed;
                let prev_dimming = state.is_screen_dimming;
                let prev_shift = (state.pixel_shift_x, state.pixel_shift_y);

                let blocked_by_fullscreen = state.test_mode == 0
                    && !state.is_screen_dimming
                    && is_fullscreen_busy(hwnd, state.dim_hwnd);

                let want_reveal = idle_ms >= reveal_threshold_ms;
                let want_dim = idle_ms >= dim_threshold_ms;

                if !blocked_by_fullscreen && (want_reveal || want_dim) {
                    if !state.is_clock_revealed {
                        let mut rc = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut rc);
                        state.should_fade_in_reveal = is_clock_obscured(hwnd, rc);
                    }
                    state.is_clock_revealed = true;

                    state.clock_alpha = if !state.should_fade_in_reveal || fade_duration_ms == 0 {
                        1.0
                    } else {
                        let start_ms = if want_reveal { reveal_threshold_ms } else { dim_threshold_ms };
                        let elapsed = idle_ms - start_ms;
                        (elapsed as f32 / fade_duration_ms as f32).clamp(0.0, 1.0)
                    };

                    if want_dim {
                        state.is_screen_dimming = true;
                        let elapsed_dim = idle_ms - dim_threshold_ms;
                        state.dim_alpha = if fade_duration_ms == 0 {
                            1.0
                        } else {
                            (elapsed_dim as f32 / fade_duration_ms as f32).clamp(0.0, 1.0)
                        };

                        if state.settings.is_pixel_shift_enabled && state.dim_alpha >= 1.0 {
                            let after_full_dim = elapsed_dim.saturating_sub(fade_duration_ms) as f64;
                            let orbit_period = if state.test_mode == 2 { 12_000.0 } else { 240_000.0 };
                            let radius = 5.0;
                            let angle = 2.0 * PI * (after_full_dim / orbit_period);
                            state.pixel_shift_x = (angle.cos() * radius).round() as i32;
                            state.pixel_shift_y = (angle.sin() * radius).round() as i32;
                        } else {
                            state.pixel_shift_x = 0;
                            state.pixel_shift_y = 0;
                        }
                    } else {
                        state.is_screen_dimming = false;
                        state.dim_alpha = 0.0;
                        state.pixel_shift_x = 0;
                        state.pixel_shift_y = 0;
                    }
                } else {
                    state.is_clock_revealed = false;
                    state.should_fade_in_reveal = true;
                    state.clock_alpha = 1.0;
                    state.is_screen_dimming = false;
                    state.dim_alpha = 0.0;
                    state.pixel_shift_x = 0;
                    state.pixel_shift_y = 0;
                }

                if state.is_screen_dimming {
                    let (vx, vy, vw, vh) = get_virtual_screen_rect();
                    // 1. Сначала поднимаем часы на самый верх (над панелью задач)
                    set_window_on_top(hwnd, true);
                    // 2. Ставим оверлей затемнения на все мониторы СТРОГО ПОД часами (insert_after = hwnd)
                    let _ = SetWindowPos(
                        state.dim_hwnd,
                        hwnd,
                        vx,
                        vy,
                        vw,
                        vh,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    set_window_opacity(state.dim_hwnd, state.dim_alpha, true);
                } else if prev_dimming {
                    let _ = ShowWindow(state.dim_hwnd, SW_HIDE);
                    if !state.is_clock_revealed {
                        set_window_on_top(hwnd, false);
                    }
                }

                if state.is_clock_revealed != prev_revealed && !state.is_screen_dimming {
                    set_window_on_top(hwnd, state.is_clock_revealed);
                }

                if (state.pixel_shift_x, state.pixel_shift_y) != prev_shift && !state.is_dragging {
                    apply_window_size_and_pos(hwnd, state);
                }

                redraw_clock(hwnd, state);
                let needs_fast_timer = state.test_mode != 0
                    || (state.is_clock_revealed && state.clock_alpha < 1.0)
                    || (state.is_screen_dimming && state.dim_alpha < 1.0);

                let desired_interval = if needs_fast_timer {
                    TIMER_FAST_MS
                } else {
                    TIMER_IDLE_MS
                };

                if state.timer_interval_ms != desired_interval {
                    state.timer_interval_ms = desired_interval;
                    let _ = SetTimer(hwnd, TIMER_MAIN, desired_interval, None);
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &*ptr;
                    open_settings_window(hwnd, state.settings.clone());
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if !state.settings.is_position_locked {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let mut rc = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut rc);
                        state.is_dragging = true;
                        state.drag_start_mouse_x = pt.x;
                        state.drag_start_mouse_y = pt.y;
                        state.drag_start_win_x = rc.left;
                        state.drag_start_win_y = rc.top;
                        let _ = SetCapture(hwnd);
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if state.is_dragging {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let dx = pt.x - state.drag_start_mouse_x;
                        let dy = pt.y - state.drag_start_mouse_y;
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            state.drag_start_win_x + dx,
                            state.drag_start_win_y + dy,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if state.is_dragging {
                        state.is_dragging = false;
                        let _ = ReleaseCapture();
                        let mut rc = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut rc);
                        state.settings.pos_x = rc.left;
                        state.settings.pos_y = rc.top;
                        state.settings.save();
                        if !state.is_clock_revealed {
                            set_window_on_top(hwnd, false);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_HOTKEY => {
                if wparam.0 as i32 == HOTKEY_EXIT_ID {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_TRAYICON => {
                if lparam.0 as u32 == WM_RBUTTONUP {
                    let menu = CreatePopupMenu().unwrap();
                    let _ = AppendMenuW(menu, MF_STRING, ID_TRAY_SETTINGS, w!("Settings..."));
                    let _ = AppendMenuW(menu, MF_STRING, ID_TRAY_RESET_POS, w!("Reset Position"));
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(menu, MF_STRING, ID_TRAY_EXIT, w!("Exit (Ctrl+Alt+Q)"));
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = SetForegroundWindow(hwnd);
                    let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, None);
                    let _ = DestroyMenu(menu);
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if ptr.is_null() {
                    return LRESULT(0);
                }
                let state = &mut *ptr;
                match wparam.0 {
                    ID_TRAY_SETTINGS => open_settings_window(hwnd, state.settings.clone()),
                    ID_TRAY_RESET_POS => {
                        state.settings.pos_x = 120;
                        state.settings.pos_y = 120;
                        state.settings.save();
                        apply_window_size_and_pos(hwnd, state);
                    }
                    ID_TRAY_EXIT => {
                        let _ = DestroyWindow(hwnd);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_SETTINGS_CHANGED => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.settings = ClockSettings::load();
                    apply_window_size_and_pos(hwnd, state);
                    redraw_clock(hwnd, state);
                }
                LRESULT(0)
            }
            WM_SETTINGS_RESET_POS => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.settings.pos_x = 120;
                    state.settings.pos_y = 120;
                    state.settings.save();
                    apply_window_size_and_pos(hwnd, state);
                }
                LRESULT(0)
            }
            WM_SETTINGS_TEST_REVEAL => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.test_mode = 1;
                    if state.timer_interval_ms != TIMER_FAST_MS {
                        state.timer_interval_ms = TIMER_FAST_MS;
                        let _ = SetTimer(hwnd, TIMER_MAIN, TIMER_FAST_MS, None);
                    }
                }
                LRESULT(0)
            }
            WM_SETTINGS_TEST_DIM => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.test_mode = 2;
                    if state.timer_interval_ms != TIMER_FAST_MS {
                        state.timer_interval_ms = TIMER_FAST_MS;
                        let _ = SetTimer(hwnd, TIMER_MAIN, TIMER_FAST_MS, None);
                    }
                }
                LRESULT(0)
            }
            WM_SETTINGS_QUIT_APP => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut AppState;
                if !ptr.is_null() {
                    let _ = Box::from_raw(ptr);
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
