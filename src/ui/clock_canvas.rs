use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

const DIGIT_SEGMENTS: [[bool; 7]; 10] = [
    [true, true, true, true, true, true, false],     // 0
    [false, true, true, false, false, false, false], // 1
    [true, true, false, true, true, false, true],    // 2
    [true, true, true, true, false, false, true],    // 3
    [false, true, true, false, false, true, true],   // 4
    [true, false, true, true, false, true, true],    // 5
    [true, false, true, true, true, true, true],     // 6
    [true, true, true, false, false, false, false],  // 7
    [true, true, true, true, true, true, true],      // 8
    [true, true, true, true, false, true, true],     // 9
];

pub fn calc_clock_width(digit_height: i32) -> i32 {
    let h = digit_height as f32;
    let digit_w = h * 0.56;
    let spacing = h * 0.14;
    let colon_w = h * 0.22;
    (4.0 * digit_w + 4.0 * spacing + colon_w).ceil() as i32
}

/// Упаковывает premultiplied BGRA (в памяти little-endian: B, G, R, A)
#[inline]
fn premultiply_bgra(rgb: (u8, u8, u8), alpha: f32) -> u32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    let r = (rgb.0 as u32 * a) / 255;
    let g = (rgb.1 as u32 * a) / 255;
    let b = (rgb.2 as u32 * a) / 255;
    (a << 24) | (r << 16) | (g << 8) | b
}

/// Рисует часы в 32-битный ARGB буфер и атомарно обновляет окно через UpdateLayeredWindow
pub fn render_clock_layered(
    hwnd: HWND,
    width: i32,
    height: i32,
    hour: u32,
    minute: u32,
    colon_visible: bool,
    active_rgb: (u8, u8, u8),
    alpha: f32,
) {
    if width <= 0 || height <= 0 {
        return;
    }

    let clamped_alpha = alpha.clamp(0.0, 1.0);
    let active_px = premultiply_bgra(active_rgb, clamped_alpha);
    let inactive_px = premultiply_bgra(active_rgb, 0.14 * clamped_alpha);

    unsafe {
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) => b,
            Err(_) => {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(None, screen_dc);
                return;
            }
        };

        let old_bm = SelectObject(mem_dc, hbm);

        let pixel_count = (width * height) as usize;
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, pixel_count);
        pixels.fill(0);

        let digit_h = height as f32;
        let digit_w = digit_h * 0.56;
        let digit_spacing = digit_h * 0.14;
        let colon_w = digit_h * 0.22;

        let digits = [hour / 10, hour % 10, minute / 10, minute % 10];
        let mut cursor_x = 0.0f32;

        for (i, &digit) in digits.iter().enumerate() {
            draw_digit_argb(
                pixels,
                width,
                height,
                digit,
                cursor_x,
                0.0,
                digit_w,
                digit_h,
                active_px,
                inactive_px,
            );
            cursor_x += digit_w + digit_spacing;

            if i == 1 {
                let px = if colon_visible { active_px } else { inactive_px };
                draw_colon_argb(pixels, width, height, cursor_x, 0.0, colon_w, digit_h, px);
                cursor_x += colon_w + digit_spacing;
            }
        }

        let mut win_rect = RECT::default();
        let _ = GetWindowRect(hwnd, &mut win_rect);
        let dst_pt = POINT {
            x: win_rect.left,
            y: win_rect.top,
        };
        let src_pt = POINT { x: 0, y: 0 };
        let size = SIZE {
            cx: width,
            cy: height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };

        let _ = UpdateLayeredWindow(
            hwnd,
            screen_dc,
            Some(&dst_pt),
            Some(&size),
            mem_dc,
            Some(&src_pt),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );

        SelectObject(mem_dc, old_bm);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
    }
}

fn fill_polygon_argb(pixels: &mut [u32], buf_w: i32, buf_h: i32, pts: &[(f32, f32)], color: u32) {
    let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).floor().max(0.0) as i32;
    let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max).ceil().min((buf_h - 1) as f32) as i32;

    let mut nodes = Vec::with_capacity(8);
    let n = pts.len();

    for y in min_y..=max_y {
        let yf = y as f32 + 0.5;
        nodes.clear();

        let mut j = n - 1;
        for i in 0..n {
            let (xi, yi) = pts[i];
            let (xj, yj) = pts[j];
            if (yi < yf && yj >= yf) || (yj < yf && yi >= yf) {
                nodes.push(xi + (yf - yi) / (yj - yi) * (xj - xi));
            }
            j = i;
        }

        nodes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let mut k = 0;
        while k + 1 < nodes.len() {
            let x_start = nodes[k].floor().max(0.0) as i32;
            let x_end = nodes[k + 1].ceil().min((buf_w - 1) as f32) as i32;
            let row_offset = (y * buf_w) as usize;
            for x in x_start..=x_end {
                pixels[row_offset + x as usize] = color;
            }
            k += 2;
        }
    }
}

fn draw_horiz_seg(
    pixels: &mut [u32],
    buf_w: i32,
    buf_h: i32,
    left: f32,
    top: f32,
    w: f32,
    t: f32,
    half_t: f32,
    gap: f32,
    y_center: f32,
    color: u32,
) {
    let pts = [
        (left + half_t + gap, top + y_center),
        (left + t + gap, top + y_center - half_t),
        (left + w - t - gap, top + y_center - half_t),
        (left + w - half_t - gap, top + y_center),
        (left + w - t - gap, top + y_center + half_t),
        (left + t + gap, top + y_center + half_t),
    ];
    fill_polygon_argb(pixels, buf_w, buf_h, &pts, color);
}

fn draw_vert_seg(
    pixels: &mut [u32],
    buf_w: i32,
    buf_h: i32,
    left: f32,
    top: f32,
    half_t: f32,
    gap: f32,
    x_center: f32,
    y_start: f32,
    y_end: f32,
    color: u32,
) {
    let pts = [
        (left + x_center, top + y_start + gap),
        (left + x_center + half_t, top + y_start + half_t + gap),
        (left + x_center + half_t, top + y_end - half_t - gap),
        (left + x_center, top + y_end - gap),
        (left + x_center - half_t, top + y_end - half_t - gap),
        (left + x_center - half_t, top + y_start + half_t + gap),
    ];
    fill_polygon_argb(pixels, buf_w, buf_h, &pts, color);
}

fn draw_digit_argb(
    pixels: &mut [u32],
    buf_w: i32,
    buf_h: i32,
    digit: u32,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    active_px: u32,
    inactive_px: u32,
) {
    let t = w * 0.19;
    let half_t = t / 2.0;
    let gap = t * 0.18;
    let mid_y = h / 2.0;
    let mask = DIGIT_SEGMENTS[(digit as usize).min(9)];
    let col = |active: bool| if active { active_px } else { inactive_px };

    // Горизонтальные: A (0), D (3), G (6)
    draw_horiz_seg(pixels, buf_w, buf_h, left, top, w, t, half_t, gap, half_t, col(mask[0]));
    draw_horiz_seg(pixels, buf_w, buf_h, left, top, w, t, half_t, gap, h - half_t, col(mask[3]));
    draw_horiz_seg(pixels, buf_w, buf_h, left, top, w, t, half_t, gap, mid_y, col(mask[6]));

    // Правые вертикальные: B (1), C (2)
    draw_vert_seg(pixels, buf_w, buf_h, left, top, half_t, gap, w - half_t, half_t, mid_y, col(mask[1]));
    draw_vert_seg(pixels, buf_w, buf_h, left, top, half_t, gap, w - half_t, mid_y, h - half_t, col(mask[2]));

    // Левые вертикальные: E (4), F (5)
    draw_vert_seg(pixels, buf_w, buf_h, left, top, half_t, gap, half_t, mid_y, h - half_t, col(mask[4]));
    draw_vert_seg(pixels, buf_w, buf_h, left, top, half_t, gap, half_t, half_t, mid_y, col(mask[5]));
}

fn draw_colon_argb(
    pixels: &mut [u32],
    buf_w: i32,
    buf_h: i32,
    left: f32,
    top: f32,
    area_w: f32,
    area_h: f32,
    color: u32,
) {
    let dot_size = area_w * 0.65;
    let x = left + (area_w - dot_size) / 2.0;
    let top_y = top + area_h * 0.30 - dot_size / 2.0;
    let bottom_y = top + area_h * 0.70 - dot_size / 2.0;

    for y0 in [top_y, bottom_y] {
        let x0 = x.floor().max(0.0) as i32;
        let x1 = (x + dot_size).ceil().min((buf_w - 1) as f32) as i32;
        let yy0 = y0.floor().max(0.0) as i32;
        let yy1 = (y0 + dot_size).ceil().min((buf_h - 1) as f32) as i32;
        for y in yy0..=yy1 {
            let row = (y * buf_w) as usize;
            for px in x0..=x1 {
                pixels[row + px as usize] = color;
            }
        }
    }
}
