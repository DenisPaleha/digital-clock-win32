use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

use crate::win32::windows_idle_detector::{
    get_color_under_cursor, is_cancel_eyedropper_down, is_left_mouse_down,
};

/// 5 предустановленных цветов (в формате 0xFFRRGGBB), как в Kotlin-версии
pub const COLOR_PRESETS: [u32; 5] = [
    0xFF8CE63C, // Lime Green
    0xFF00E5FF, // Cyan
    0xFFFFB300, // Amber
    0xFFFF4D4D, // Red
    0xFFFFFFFF, // White
];

/// Преобразует 0xFFRRGGBB -> (h: 0..360, s: 0..1, v: 0..1)
pub fn color_to_hsv(color_hex: u32) -> (f32, f32, f32) {
    let r = ((color_hex >> 16) & 0xFF) as f32 / 255.0;
    let g = ((color_hex >> 8) & 0xFF) as f32 / 255.0;
    let b = (color_hex & 0xFF) as f32 / 255.0;

    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let h = if delta == 0.0 {
        0.0
    } else if (max - r).abs() < f32::EPSILON {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() < f32::EPSILON {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };

    let s = if max == 0.0 { 0.0 } else { delta / max };
    let v = max;
    (h, s, v)
}

/// Преобразует HSV (h: 0..360, s: 0..1, v: 0..1) -> 0xFFRRGGBB
pub fn hsv_to_color(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);

    let c = v * s;
    let x = c * (1.0 - (((h / 60.0).rem_euclid(2.0)) - 1.0).abs());
    let m = v - c;

    let (r1, g1, b1) = match h as i32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };

    let r = ((r1 + m) * 255.0).round() as u32;
    let g = ((g1 + m) * 255.0).round() as u32;
    let b = ((b1 + m) * 255.0).round() as u32;
    0xFF000000 | (r << 16) | (g << 8) | b
}

/// Парсит строку "#RRGGBB" или "RRGGBB" в 0xFFRRGGBB
pub fn parse_hex_color(text: &str) -> Option<u32> {
    let clean = text.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    let rgb = u32::from_str_radix(clean, 16).ok()?;
    Some(0xFF000000 | rgb)
}

/// Форматирует 0xFFRRGGBB в строку "#RRGGBB"
pub fn format_hex_color(color_hex: u32) -> String {
    format!("#{:06X}", color_hex & 0xFFFFFF)
}

/// Преобразует 0xFFRRGGBB в Win32 COLORREF (0x00BBGGRR)
pub fn hex_to_colorref(color_hex: u32) -> COLORREF {
    let r = (color_hex >> 16) & 0xFF;
    let g = (color_hex >> 8) & 0xFF;
    let b = color_hex & 0xFF;
    COLORREF((b << 16) | (g << 8) | r)
}

/// Рисует квадрат выбора насыщенности/яркости (SV) для заданного оттенка `hue`
pub fn draw_sv_square(hdc: HDC, rect: RECT, hue: f32, sat: f32, val: f32) {
    let w = (rect.right - rect.left).max(1);
    let h = (rect.bottom - rect.top).max(1);
    let step = 4; // Рисуем блоками 4x4 для высокой скорости через GDI

    unsafe {
        let mut y = 0;
        while y < h {
            let v = 1.0 - (y as f32 / h as f32);
            let mut x = 0;
            while x < w {
                let s = x as f32 / w as f32;
                let color = hex_to_colorref(hsv_to_color(hue, s, v));
                let brush = CreateSolidBrush(color);
                let cell = RECT {
                    left: rect.left + x,
                    top: rect.top + y,
                    right: (rect.left + x + step).min(rect.right),
                    bottom: (rect.top + y + step).min(rect.bottom),
                };
                let _ = FillRect(hdc, &cell, brush);
                let _ = DeleteObject(brush);
                x += step;
            }
            y += step;
        }

        // Маркер текущего цвета
        let mx = rect.left + (sat.clamp(0.0, 1.0) * w as f32).round() as i32;
        let my = rect.top + ((1.0 - val.clamp(0.0, 1.0)) * h as f32).round() as i32;
        let white_pen = CreatePen(PS_SOLID, 2, COLORREF(0x00FFFFFF));
        let null_brush = GetStockObject(NULL_BRUSH);
        let old_pen = SelectObject(hdc, white_pen);
        let old_brush = SelectObject(hdc, null_brush);
        let _ = Ellipse(hdc, mx - 6, my - 6, mx + 6, my + 6);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(white_pen);
    }
}

/// Рисует горизонтальный ползунок оттенка (Hue 0..360)
pub fn draw_hue_bar(hdc: HDC, rect: RECT, hue: f32) {
    let w = (rect.right - rect.left).max(1);
    unsafe {
        let mut x = 0;
        while x < w {
            let h_deg = (x as f32 / w as f32) * 360.0;
            let color = hex_to_colorref(hsv_to_color(h_deg, 1.0, 1.0));
            let brush = CreateSolidBrush(color);
            let col = RECT {
                left: rect.left + x,
                top: rect.top,
                right: (rect.left + x + 2).min(rect.right),
                bottom: rect.bottom,
            };
            let _ = FillRect(hdc, &col, brush);
            let _ = DeleteObject(brush);
            x += 2;
        }

        // Ползунок текущего оттенка
        let tx = rect.left + ((hue.clamp(0.0, 360.0) / 360.0) * w as f32).round() as i32;
        let cy = (rect.top + rect.bottom) / 2;
        let white_pen = CreatePen(PS_SOLID, 2, COLORREF(0x00FFFFFF));
        let null_brush = GetStockObject(NULL_BRUSH);
        let old_pen = SelectObject(hdc, white_pen);
        let old_brush = SelectObject(hdc, null_brush);
        let _ = Ellipse(hdc, tx - 7, cy - 7, tx + 7, cy + 7);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(white_pen);
    }
}

// ---------- Баннер экранной пипетки (Screen Eyedropper) ----------

struct EyedropperState {
    initial_color: u32,
    sampled_color: u32,
    waiting_lmb_release: bool,
    result_color: Option<u32>,
    done: bool,
}

const TIMER_EYEDROPPER: usize = 5001;

/// Открывает компактный верхний баннер пипетки и возвращает выбранный цвет (или None при отмене).
/// Блокирует только собственный цикл сообщений баннера до клика ЛКМ или отмены ПКМ/Esc.
pub fn run_screen_eyedropper(initial_color: u32) -> Option<u32> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class_name = w!("DigitalClockEyedropperClass");

        let wc = WNDCLASSW {
            lpfnWndProc: Some(eyedropper_wndproc),
            hInstance: instance.into(),
            lpszClassName: class_name,
            hCursor: LoadCursorW(None, IDC_CROSS).ok()?,
            hbrBackground: CreateSolidBrush(COLORREF(0x001D1816)), // #16181D
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let win_w = 500;
        let win_h = 52;
        let x = (screen_w - win_w) / 2;
        let y = 16;

        let mut state = Box::new(EyedropperState {
            initial_color,
            sampled_color: initial_color,
            waiting_lmb_release: true,
            result_color: None,
            done: false,
        });

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("Screen Eyedropper"),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            win_w,
            win_h,
            None,
            None,
            instance,
            Some((&mut *state as *mut EyedropperState).cast()),
        )
            .ok()?;

        let _ = SetTimer(hwnd, TIMER_EYEDROPPER, 30, None);

        let mut msg = MSG::default();
        while !state.done && GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = KillTimer(hwnd, TIMER_EYEDROPPER);
        let _ = DestroyWindow(hwnd);
        state.result_color
    }
}

extern "system" fn eyedropper_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_NCCREATE => {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
                LRESULT(1)
            }
            WM_TIMER => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EyedropperState;
                if ptr.is_null() {
                    return LRESULT(0);
                }
                let state = &mut *ptr;

                if state.waiting_lmb_release {
                    if !is_left_mouse_down() {
                        state.waiting_lmb_release = false;
                    }
                    return LRESULT(0);
                }

                if is_cancel_eyedropper_down() {
                    state.result_color = None;
                    state.done = true;
                    PostQuitMessage(0);
                    return LRESULT(0);
                }

                if let Some(pixel) = get_color_under_cursor() {
                    if pixel != state.sampled_color {
                        state.sampled_color = pixel;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }

                if is_left_mouse_down() {
                    state.result_color = Some(state.sampled_color);
                    state.done = true;
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EyedropperState;
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);

                if !ptr.is_null() {
                    let state = &*ptr;
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);

                    let bg_brush = CreateSolidBrush(COLORREF(0x001D1816));
                    let _ = FillRect(hdc, &rc, bg_brush);
                    let _ = DeleteObject(bg_brush);

                    let border_brush = CreateSolidBrush(hex_to_colorref(state.sampled_color));
                    let _ = FrameRect(hdc, &rc, border_brush);
                    let _ = DeleteObject(border_brush);

                    // Кружок текущего цвета
                    let swatch_brush = CreateSolidBrush(hex_to_colorref(state.sampled_color));
                    let white_pen = CreatePen(PS_SOLID, 1, COLORREF(0x00FFFFFF));
                    let old_brush = SelectObject(hdc, swatch_brush);
                    let old_pen = SelectObject(hdc, white_pen);
                    let _ = Ellipse(hdc, 16, 14, 40, 38);
                    SelectObject(hdc, old_pen);
                    SelectObject(hdc, old_brush);
                    let _ = DeleteObject(white_pen);
                    let _ = DeleteObject(swatch_brush);

                    // Текст
                    let _ = SetBkMode(hdc, TRANSPARENT);
                    let _ = SetTextColor(hdc, COLORREF(0x00FFFFFF));
                    let label = format!(
                        "Click any color on screen ({})   |   Esc / RMB: Cancel",
                        format_hex_color(state.sampled_color)
                    );
                    let mut wide: Vec<u16> = label.encode_utf16().collect();
                    let mut text_rc = RECT {
                        left: 52,
                        top: 0,
                        right: rc.right - 12,
                        bottom: rc.bottom,
                    };
                    let _ = DrawTextW(
                        hdc,
                        &mut wide,
                        &mut text_rc,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                }

                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_CLOSE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EyedropperState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.result_color = None;
                    state.done = true;
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
