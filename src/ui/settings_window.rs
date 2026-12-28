use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::*,
            Input::KeyboardAndMouse::EnableWindow,
            WindowsAndMessaging::*,
        },
    },
};

use crate::model::clock_settings::{
    delay_min_to_index, index_to_delay_min, ClockSettings, DELAY_STEPS_MIN,
};

use crate::ui::color_picker_section::{
    color_to_hsv, draw_hue_bar, draw_sv_square, format_hex_color, hex_to_colorref, hsv_to_color,
    run_screen_eyedropper, COLOR_PRESETS,
};

use crate::win32::windows_idle_detector::set_auto_start_enabled;

// ID элементов управления
const TBM_GETPOS: u32 = WM_USER;
const TBM_SETPOS: u32 = WM_USER + 5;
const TBM_SETRANGE: u32 = WM_USER + 6;
const ID_SLIDER_HEIGHT: i32 = 2001;
const ID_SLIDER_REVEAL: i32 = 2002;
const ID_SLIDER_DIM: i32 = 2003;
const ID_SLIDER_FADE: i32 = 2004;

const ID_LBL_HEIGHT: i32 = 2101;
const ID_LBL_REVEAL: i32 = 2102;
const ID_LBL_DIM: i32 = 2103;
const ID_LBL_FADE: i32 = 2104;
const ID_LBL_HEX: i32 = 2105;

const ID_CHK_LOCK: i32 = 2201;
const ID_CHK_PIXEL_SHIFT: i32 = 2202;
const ID_CHK_AUTOSTART: i32 = 2203;

const ID_BTN_EYEDROPPER: i32 = 2301;
const ID_BTN_TEST_REVEAL: i32 = 2302;
const ID_BTN_TEST_DIM: i32 = 2303;
const ID_BTN_RESET_POS: i32 = 2304;
const ID_BTN_QUIT_APP: i32 = 2305;
const ID_BTN_DONE: i32 = 2306;

const ID_PRESET_BASE: i32 = 2400; // 2400..=2404

// Координаты кастомного блока выбора цвета (SV-квадрат и полоса Hue)
const SV_RECT: RECT = RECT { left: 20, top: 158, right: 396, bottom: 256 };
const HUE_RECT: RECT = RECT { left: 20, top: 266, right: 396, bottom: 284 };

// Константы сообщений для уведомления главного окна часов
pub const WM_SETTINGS_CHANGED: u32 = WM_USER + 10;
pub const WM_SETTINGS_RESET_POS: u32 = WM_USER + 11;
pub const WM_SETTINGS_TEST_REVEAL: u32 = WM_USER + 12;
pub const WM_SETTINGS_TEST_DIM: u32 = WM_USER + 13;
pub const WM_SETTINGS_QUIT_APP: u32 = WM_USER + 14;

struct SettingsWinState {
    owner_hwnd: HWND,
    settings: ClockSettings,
    hue: f32,
    sat: f32,
    val: f32,
    dragging_sv: bool,
    dragging_hue: bool,
    h_font: HFONT,
    big_icon: HICON,
    small_icon: HICON,
}

static mut SETTINGS_HWND: HWND = HWND(std::ptr::null_mut());

/// Открывает окно настроек (или активирует, если оно уже открыто)
pub fn open_settings_window(owner_hwnd: HWND, current_settings: ClockSettings) {
    unsafe {
        if !SETTINGS_HWND.0.is_null() && IsWindow(SETTINGS_HWND).as_bool() {
            let _ = ShowWindow(SETTINGS_HWND, SW_RESTORE);
            let _ = SetForegroundWindow(SETTINGS_HWND);
            return;
        }

        let instance = match GetModuleHandleW(None) {
            Ok(i) => i,
            Err(_) => return,
        };
        let class_name = w!("DigitalClockSettingsClass");

        let big_icon = LoadImageW(
            instance,
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            LR_DEFAULTCOLOR,
        )
            .ok()
            .map(|h| HICON(h.0))
            .unwrap_or_else(|| LoadIconW(None, IDI_APPLICATION).unwrap());

        let small_icon = LoadImageW(
            instance,
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
            .ok()
            .map(|h| HICON(h.0))
            .unwrap_or(big_icon);

        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wndproc),
            hInstance: instance.into(),
            lpszClassName: class_name,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            hIcon: big_icon,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let (h, s, v) = color_to_hsv(current_settings.color_hex);
        let h_font = CreateFontW(
            -13,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            0,
            w!("Segoe UI"),
        );

        let state = Box::new(SettingsWinState {
            owner_hwnd,
            settings: current_settings,
            hue: h,
            sat: s,
            val: v,
            dragging_sv: false,
            dragging_hue: false,
            h_font,
            big_icon,
            small_icon,
        });

        let win_w = 440;
        let win_h = 700;
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let x = (screen_w - win_w) / 2;
        let y = (screen_h - win_h) / 2;

        let title = format!("Digital Clock v{}", env!("CARGO_PKG_VERSION"));
        let title_wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class_name,
            PCWSTR(title_wide.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            x,
            y,
            win_w,
            win_h,
            None, // было owner_hwnd — отвязываем Z-order окна настроек от часов
            None,
            instance,
            Some(Box::into_raw(state).cast()),
        );

        if let Ok(h) = hwnd {
            SETTINGS_HWND = h;
            let _ = SendMessageW(
                h,
                WM_SETICON,
                WPARAM(ICON_BIG as usize),
                LPARAM(big_icon.0 as isize),
            );
            let _ = SendMessageW(
                h,
                WM_SETICON,
                WPARAM(ICON_SMALL as usize),
                LPARAM(small_icon.0 as isize),
            );
        }
    }
}


unsafe fn create_ctrl(
    parent: HWND,
    class: PCWSTR,
    text: &str,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
    font: HFONT,
) -> HWND {
    let instance = GetModuleHandleW(None).unwrap_or_default();
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE::default(),
        class,
        PCWSTR(wide.as_ptr()),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as *mut _),
        instance,
        None,
    )
        .unwrap_or_default();

    if !hwnd.0.is_null() && !font.0.is_null() {
        let _ = SendMessageW(hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    }
    hwnd
}

unsafe fn init_trackbar(hwnd: HWND, min: i32, max: i32, pos: i32) {
    let range = ((max as u16 as usize) << 16) | (min as u16 as usize);
    let _ = SendMessageW(hwnd, TBM_SETRANGE, WPARAM(1), LPARAM(range as isize));
    let _ = SendMessageW(hwnd, TBM_SETPOS, WPARAM(1), LPARAM(pos as isize));
}

unsafe fn set_label_text(parent: HWND, id: i32, text: &str) {
    if let Ok(ctrl) = GetDlgItem(parent, id) {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
    }
}

unsafe fn set_ctrl_enabled(parent: HWND, id: i32, enabled: bool) {
    if let Ok(ctrl) = GetDlgItem(parent, id) {
        let _ = EnableWindow(ctrl, enabled);
    }
}

fn format_delay_label(prefix: &str, min: i32) -> String {
    if min <= 0 {
        format!("{}: OFF", prefix)
    } else {
        format!("{}: {} min", prefix, min)
    }
}

unsafe fn notify_owner(state: &mut SettingsWinState, msg: u32) {
    // Подтягиваем актуальные pos_x / pos_y с диска, чтобы не затереть только что перетянутую позицию
    let latest = ClockSettings::load();
    state.settings.pos_x = latest.pos_x;
    state.settings.pos_y = latest.pos_y;
    state.settings.save();
    let _ = PostMessageW(state.owner_hwnd, msg, WPARAM(0), LPARAM(0));
}

unsafe fn update_color_ui(hwnd: HWND, state: &mut SettingsWinState, new_hex: u32) {
    state.settings.color_hex = new_hex;
    let (h, s, v) = color_to_hsv(new_hex);
    state.hue = h;
    state.sat = s;
    state.val = v;

    let r = (new_hex >> 16) & 0xFF;
    let g = (new_hex >> 8) & 0xFF;
    let b = new_hex & 0xFF;
    set_label_text(
        hwnd,
        ID_LBL_HEX,
        &format!("Color: {}   (R:{}  G:{}  B:{})", format_hex_color(new_hex), r, g, b),
    );
    let _ = InvalidateRect(hwnd, Some(&SV_RECT), false);
    let _ = InvalidateRect(hwnd, Some(&HUE_RECT), false);
    notify_owner(state, WM_SETTINGS_CHANGED);
}

unsafe fn pt_in_rect(rc: &RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x <= rc.right && y >= rc.top && y <= rc.bottom
}

extern "system" fn settings_wndproc(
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
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CREATE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsWinState;
                if ptr.is_null() {
                    return LRESULT(0);
                }
                let state = &*ptr;
                let f = state.h_font;
                let s = &state.settings;


                // Заголовок и кнопка Quit App
                create_ctrl(hwnd, w!("STATIC"), "Settings", WINDOW_STYLE(0), 20, 14, 200, 22, 0, f);
                create_ctrl(hwnd, w!("BUTTON"), "Quit App", WINDOW_STYLE(BS_PUSHBUTTON as u32), 316, 10, 80, 26, ID_BTN_QUIT_APP, f);

                // 1. Размер часов
                create_ctrl(
                    hwnd,
                    w!("STATIC"),
                    &format!("1. Clock Size (Height): {} dp", s.clock_height_dp.round() as i32),
                    WINDOW_STYLE(0),
                    20, 48, 360, 20, ID_LBL_HEIGHT, f,
                );
                let tb_h = create_ctrl(hwnd, TRACKBAR_CLASSW, "", WINDOW_STYLE(TBS_HORZ), 16, 70, 384, 28, ID_SLIDER_HEIGHT, f);
                init_trackbar(tb_h, 50, 350, s.clock_height_dp.round() as i32);

                // 2. Цвет сегментов
                create_ctrl(hwnd, w!("STATIC"), "2. Segment Color:", WINDOW_STYLE(0), 20, 108, 130, 20, 0, f);

                let preset_names = ["Green", "Cyan", "Amber", "Red", "White"];
                for (i, name) in preset_names.iter().enumerate() {
                    create_ctrl(
                        hwnd,
                        w!("BUTTON"),
                        name,
                        WINDOW_STYLE(BS_PUSHBUTTON as u32),
                        20 + (i as i32) * 52, 128, 48, 24,
                        ID_PRESET_BASE + i as i32, f,
                    );
                }
                create_ctrl(hwnd, w!("BUTTON"), "Eyedropper", WINDOW_STYLE(BS_PUSHBUTTON as u32), 296, 128, 100, 24, ID_BTN_EYEDROPPER, f);

                // Подпись HEX / RGB под SV-квадратом и Hue-полосой
                let r = (s.color_hex >> 16) & 0xFF;
                let g = (s.color_hex >> 8) & 0xFF;
                let b = s.color_hex & 0xFF;
                create_ctrl(
                    hwnd,
                    w!("STATIC"),
                    &format!("Color: {}   (R:{}  G:{}  B:{})", format_hex_color(s.color_hex), r, g, b),
                    WINDOW_STYLE(0),
                    20, 290, 376, 20, ID_LBL_HEX, f,
                );

                let max_step_idx = (DELAY_STEPS_MIN.len() - 1) as i32;

                // 3. Показ поверх окон
                create_ctrl(
                    hwnd,
                    w!("STATIC"),
                    &format_delay_label("3. Reveal Over Active Windows", s.clock_reveal_delay_min),
                    WINDOW_STYLE(0),
                    20, 322, 260, 20, ID_LBL_REVEAL, f,
                );
                let btn_test_r = create_ctrl(hwnd, w!("BUTTON"), "Test Reveal (3s)", WINDOW_STYLE(BS_PUSHBUTTON as u32), 286, 318, 110, 24, ID_BTN_TEST_REVEAL, f);
                let _ = EnableWindow(btn_test_r, s.clock_reveal_delay_min > 0);
                let tb_r = create_ctrl(hwnd, TRACKBAR_CLASSW, "", WINDOW_STYLE(TBS_HORZ), 16, 344, 384, 28, ID_SLIDER_REVEAL, f);
                init_trackbar(tb_r, 0, max_step_idx, delay_min_to_index(s.clock_reveal_delay_min));

                // 4. Затемнение экрана
                create_ctrl(
                    hwnd,
                    w!("STATIC"),
                    &format_delay_label("4. Dim Screen After Reveal", s.screen_dim_delay_min),
                    WINDOW_STYLE(0),
                    20, 382, 260, 20, ID_LBL_DIM, f,
                );
                let btn_test_d = create_ctrl(hwnd, w!("BUTTON"), "Test Dim (3s)", WINDOW_STYLE(BS_PUSHBUTTON as u32), 286, 378, 110, 24, ID_BTN_TEST_DIM, f);
                let _ = EnableWindow(btn_test_d, s.screen_dim_delay_min > 0);
                let tb_d = create_ctrl(hwnd, TRACKBAR_CLASSW, "", WINDOW_STYLE(TBS_HORZ), 16, 404, 384, 28, ID_SLIDER_DIM, f);
                init_trackbar(tb_d, 0, max_step_idx, delay_min_to_index(s.screen_dim_delay_min));

                create_ctrl(
                    hwnd,
                    w!("STATIC"),
                    &format!("Fade-in / Dimming Duration: {} s", s.fade_duration_sec),
                    WINDOW_STYLE(0),
                    20, 438, 360, 20, ID_LBL_FADE, f,
                );
                let tb_f = create_ctrl(hwnd, TRACKBAR_CLASSW, "", WINDOW_STYLE(TBS_HORZ), 16, 458, 384, 28, ID_SLIDER_FADE, f);
                init_trackbar(tb_f, 0, 50, s.fade_duration_sec);

                // 5-7. Чекбоксы
                let chk_lock = create_ctrl(
                    hwnd, w!("BUTTON"), "5. Lock Position on Desktop",
                    WINDOW_STYLE(BS_AUTOCHECKBOX as u32), 20, 494, 360, 22, ID_CHK_LOCK, f,
                );
                let _ = SendMessageW(chk_lock, BM_SETCHECK, WPARAM(if s.is_position_locked { BST_CHECKED.0 as usize } else { 0 }), LPARAM(0));

                let chk_ps = create_ctrl(
                    hwnd, w!("BUTTON"), "6. OLED Burn-in Protection (Pixel Shift)",
                    WINDOW_STYLE(BS_AUTOCHECKBOX as u32), 20, 518, 360, 22, ID_CHK_PIXEL_SHIFT, f,
                );
                let _ = SendMessageW(chk_ps, BM_SETCHECK, WPARAM(if s.is_pixel_shift_enabled { BST_CHECKED.0 as usize } else { 0 }), LPARAM(0));

                let chk_auto = create_ctrl(
                    hwnd, w!("BUTTON"), "7. Launch at Windows Startup",
                    WINDOW_STYLE(BS_AUTOCHECKBOX as u32), 20, 542, 360, 22, ID_CHK_AUTOSTART, f,
                );
                let _ = SendMessageW(chk_auto, BM_SETCHECK, WPARAM(if s.is_auto_start_enabled { BST_CHECKED.0 as usize } else { 0 }), LPARAM(0));

                // Нижние кнопки
                create_ctrl(hwnd, w!("BUTTON"), "Reset Position", WINDOW_STYLE(BS_PUSHBUTTON as u32), 20, 574, 120, 28, ID_BTN_RESET_POS, f);
                create_ctrl(hwnd, w!("BUTTON"), "Done", WINDOW_STYLE(BS_DEFPUSHBUTTON as u32), 306, 574, 90, 28, ID_BTN_DONE, f);

                LRESULT(0)
            }
            WM_HSCROLL => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsWinState;
                if ptr.is_null() {
                    return LRESULT(0);
                }
                let state = &mut *ptr;
                let ctrl = HWND(lparam.0 as *mut _);
                let id = GetDlgCtrlID(ctrl);
                let pos = SendMessageW(ctrl, TBM_GETPOS, WPARAM(0), LPARAM(0)).0 as i32;

                match id {
                    ID_SLIDER_HEIGHT => {
                        state.settings.clock_height_dp = pos as f32;
                        set_label_text(hwnd, ID_LBL_HEIGHT, &format!("1. Clock Size (Height): {} dp", pos));
                    }
                    ID_SLIDER_REVEAL => {
                        let val = index_to_delay_min(pos);
                        state.settings.clock_reveal_delay_min = val;
                        set_label_text(hwnd, ID_LBL_REVEAL, &format_delay_label("3. Reveal Over Active Windows", val));
                        set_ctrl_enabled(hwnd, ID_BTN_TEST_REVEAL, val > 0);
                    }
                    ID_SLIDER_DIM => {
                        let val = index_to_delay_min(pos);
                        state.settings.screen_dim_delay_min = val;
                        set_label_text(hwnd, ID_LBL_DIM, &format_delay_label("4. Dim Screen After Reveal", val));
                        set_ctrl_enabled(hwnd, ID_BTN_TEST_DIM, val > 0);
                    }
                    ID_SLIDER_FADE => {
                        state.settings.fade_duration_sec = pos;
                        set_label_text(hwnd, ID_LBL_FADE, &format!("Fade-in / Dimming Duration: {} s", pos));
                    }
                    _ => return LRESULT(0),
                }
                notify_owner(state, WM_SETTINGS_CHANGED);
                LRESULT(0)
            }
            WM_COMMAND => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsWinState;
                if ptr.is_null() {
                    return LRESULT(0);
                }
                let state = &mut *ptr;
                let id = (wparam.0 & 0xFFFF) as i32;

                if (ID_PRESET_BASE..ID_PRESET_BASE + COLOR_PRESETS.len() as i32).contains(&id) {
                    let idx = (id - ID_PRESET_BASE) as usize;
                    update_color_ui(hwnd, state, COLOR_PRESETS[idx]);
                    return LRESULT(0);
                }

                match id {
                    ID_CHK_LOCK => {
                        let checked = SendMessageW(HWND(lparam.0 as *mut _), BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED.0 as isize;
                        state.settings.is_position_locked = checked;
                        notify_owner(state, WM_SETTINGS_CHANGED);
                    }
                    ID_CHK_PIXEL_SHIFT => {
                        let checked = SendMessageW(HWND(lparam.0 as *mut _), BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED.0 as isize;
                        state.settings.is_pixel_shift_enabled = checked;
                        notify_owner(state, WM_SETTINGS_CHANGED);
                    }
                    ID_CHK_AUTOSTART => {
                        let checked = SendMessageW(HWND(lparam.0 as *mut _), BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED.0 as isize;
                        let _ = set_auto_start_enabled(checked);
                        state.settings.is_auto_start_enabled = checked;
                        notify_owner(state, WM_SETTINGS_CHANGED);
                    }
                    ID_BTN_EYEDROPPER => {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        if let Some(picked) = run_screen_eyedropper(state.settings.color_hex) {
                            update_color_ui(hwnd, state, picked);
                        }
                        let _ = ShowWindow(hwnd, SW_SHOW);
                        let _ = SetForegroundWindow(hwnd);
                    }
                    ID_BTN_TEST_REVEAL => {
                        let _ = PostMessageW(state.owner_hwnd, WM_SETTINGS_TEST_REVEAL, WPARAM(0), LPARAM(0));
                        let _ = DestroyWindow(hwnd);
                    }
                    ID_BTN_TEST_DIM => {
                        let _ = PostMessageW(state.owner_hwnd, WM_SETTINGS_TEST_DIM, WPARAM(0), LPARAM(0));
                        let _ = DestroyWindow(hwnd);
                    }
                    ID_BTN_RESET_POS => {
                        let _ = PostMessageW(state.owner_hwnd, WM_SETTINGS_RESET_POS, WPARAM(0), LPARAM(0));
                    }
                    ID_BTN_QUIT_APP => {
                        let _ = PostMessageW(state.owner_hwnd, WM_SETTINGS_QUIT_APP, WPARAM(0), LPARAM(0));
                        let _ = DestroyWindow(hwnd);
                    }
                    ID_BTN_DONE => {
                        let _ = DestroyWindow(hwnd);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsWinState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    let x = (lparam.0 & 0xFFFF) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    if pt_in_rect(&SV_RECT, x, y) {
                        state.dragging_sv = true;
                        let s = ((x - SV_RECT.left) as f32 / (SV_RECT.right - SV_RECT.left) as f32).clamp(0.0, 1.0);
                        let v = (1.0 - (y - SV_RECT.top) as f32 / (SV_RECT.bottom - SV_RECT.top) as f32).clamp(0.0, 1.0);
                        update_color_ui(hwnd, state, hsv_to_color(state.hue, s, v));
                    } else if pt_in_rect(&HUE_RECT, x, y) {
                        state.dragging_hue = true;
                        let h = ((x - HUE_RECT.left) as f32 / (HUE_RECT.right - HUE_RECT.left) as f32 * 360.0).clamp(0.0, 360.0);
                        update_color_ui(hwnd, state, hsv_to_color(h, state.sat, state.val));
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsWinState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    let x = (lparam.0 & 0xFFFF) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    if state.dragging_sv {
                        let s = ((x - SV_RECT.left) as f32 / (SV_RECT.right - SV_RECT.left) as f32).clamp(0.0, 1.0);
                        let v = (1.0 - (y - SV_RECT.top) as f32 / (SV_RECT.bottom - SV_RECT.top) as f32).clamp(0.0, 1.0);
                        update_color_ui(hwnd, state, hsv_to_color(state.hue, s, v));
                    } else if state.dragging_hue {
                        let h = ((x - HUE_RECT.left) as f32 / (HUE_RECT.right - HUE_RECT.left) as f32 * 360.0).clamp(0.0, 360.0);
                        update_color_ui(hwnd, state, hsv_to_color(h, state.sat, state.val));
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsWinState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.dragging_sv = false;
                    state.dragging_hue = false;
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsWinState;
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !ptr.is_null() {
                    let state = &*ptr;
                    draw_sv_square(hdc, SV_RECT, state.hue, state.sat, state.val);
                    draw_hue_bar(hdc, HUE_RECT, state.hue);

                    // Маленький квадратик превью цвета справа от HEX-строки
                    let preview = RECT { left: 368, top: 289, right: 396, bottom: 311 };
                    let brush = CreateSolidBrush(hex_to_colorref(state.settings.color_hex));
                    let _ = FillRect(hdc, &preview, brush);
                    let _ = DeleteObject(brush);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_DESTROY => {
                SETTINGS_HWND = HWND(std::ptr::null_mut());
                let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut SettingsWinState;
                if !ptr.is_null() {
                    let state = Box::from_raw(ptr);
                    if !state.h_font.0.is_null() {
                        let _ = DeleteObject(state.h_font);
                    }
                    if !state.small_icon.0.is_null() && state.small_icon != state.big_icon {
                        let _ = DestroyIcon(state.small_icon);
                    }
                    if !state.big_icon.0.is_null() {
                        let _ = DestroyIcon(state.big_icon);
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
