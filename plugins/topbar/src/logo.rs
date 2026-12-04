//! topbar: the picture on the Start button. Eight drawn models and the user's own image, chosen in the gear menu (Buttons on
//! the bar -> Start logo); the choice is a number in the topbar options (0 = the Windows tiles, as always). The own image is
//! copied to %ProgramData%\WinRust\start-logo-custom.img when picked, so the original may be moved or deleted.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::Graphics::GdiPlus::{
    GdipAddPathLine, GdipCreateLineBrushFromRectI, GdipDisposeImage, GdipGetImageHeight, GdipGetImageWidth, GdipLoadImageFromFile, GdipDrawImageRectI,
    GdipSetInterpolationMode, GpImage, GpLineGradient, InterpolationModeHighQualityBicubic, LinearGradientModeForwardDiagonal, Rect, WrapModeTile,
};

/// The number of the own-image model: the last one.
const OWN: usize = 8;

/// Names of the models, in the order of the number that is stored.
pub(crate) fn names() -> [&'static str; 9] {
    [
        t!("Windows", "Windows", tr: "Windows"),
        t!("Градиент", "Gradient", tr: "Degrade"),
        t!("Шар", "Orb", tr: "Küre"),
        t!("Плитка приложения", "App tile", tr: "Uygulama karosu"),
        t!("Точки", "Dots", tr: "Noktalar"),
        t!("Меню", "Menu", tr: "Menü"),
        t!("Цветок", "Flower", tr: "Çiçek"),
        t!("Ромб", "Diamond", tr: "Elmas"),
        t!("Своя картинка…", "Own image…", tr: "Kendi görselim…"),
    ]
}

/// The model in use.
pub(crate) fn model() -> usize {
    opt(Opt::StartLogo) as usize % names().len()
}

fn argb(c: u32) -> u32 {
    0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255) // COLORREF -> ARGB
}

enum Shape {
    Round(f32),
    Diamond,
}

/// A shape filled with a diagonal gradient from `c1` (top left) to `c2`, anti-aliased.
unsafe fn gfill(dc: HDC, l: i32, tp: i32, w: i32, h: i32, c1: u32, c2: u32, shape: Shape) {
    if w <= 0 || h <= 0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return fill(dc, RECT { left: l, top: tp, right: l + w, bottom: tp + h }, c1, 0);
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let (x, y, fw, fh) = (l as f32, tp as f32, w as f32, h as f32);
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    match shape {
        Shape::Round(r) => {
            let d = r.min(fw).min(fh).max(0.5);
            GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(path, x + fw - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(path, x + fw - d, y + fh - d, d, d, 0.0, 90.0);
            GdipAddPathArc(path, x, y + fh - d, d, d, 90.0, 90.0);
        }
        Shape::Diamond => {
            let (cx, cy) = (x + fw / 2.0, y + fh / 2.0);
            GdipAddPathLine(path, cx, y, x + fw, cy);
            GdipAddPathLine(path, x + fw, cy, cx, y + fh);
            GdipAddPathLine(path, cx, y + fh, x, cy);
        }
    }
    GdipClosePathFigure(path);
    let rect = Rect { X: l, Y: tp, Width: w, Height: h };
    let mut br: *mut GpLineGradient = null_mut();
    if GdipCreateLineBrushFromRectI(&rect, argb(c1), argb(c2), LinearGradientModeForwardDiagonal, WrapModeTile, &mut br) == 0 {
        GdipFillPath(g, br as *mut GpBrush, path);
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

thread_local! {
    static IMG: Cell<(*mut GpImage, bool)> = const { Cell::new((null_mut(), false)) }; // the own image, and whether loading was tried
}

fn own_path() -> Option<std::path::PathBuf> {
    std::env::var_os("ProgramData").map(|p| std::path::PathBuf::from(p).join("WinRust").join("start-logo-custom.img"))
}

/// Forgets the loaded own image (it is read again on the next draw).
pub(crate) fn reload() {
    let (img, _) = IMG.replace((null_mut(), false));
    if !img.is_null() {
        unsafe { GdipDisposeImage(img) };
    }
}

pub(crate) fn has_own() -> bool {
    own_path().is_some_and(|p| p.exists())
}

unsafe fn own_image() -> *mut GpImage {
    let (img, tried) = IMG.get();
    if tried {
        return img;
    }
    let mut out: *mut GpImage = null_mut();
    if let Some(p) = own_path() {
        let w = wide(&p.to_string_lossy());
        if GdipLoadImageFromFile(w.as_ptr(), &mut out) != 0 {
            out = null_mut();
        }
    }
    IMG.set((out, true));
    out
}

/// Asks for a picture (png, jpg, bmp, gif, ico...) and keeps a copy of it as the own image. False when cancelled or unreadable.
pub(crate) unsafe fn pick() -> bool {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let mut file = [0u16; 1024];
    let title = wide(t!("Выберите картинку для кнопки Пуск", "Pick a picture for the Start button", tr: "Başlat düğmesi için bir görsel seçin"));
    let filter: Vec<u16> = "Images\0*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.ico;*.tif;*.tiff\0\0".encode_utf16().collect();
    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if GetOpenFileNameW(&mut ofn) == 0 {
        return false;
    }
    let n = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    let src = String::from_utf16_lossy(&file[..n]);
    let Some(dst) = own_path() else { return false };
    let mut probe: *mut GpImage = null_mut();
    if GdipLoadImageFromFile(file.as_ptr(), &mut probe) != 0 || probe.is_null() {
        return false; // not a picture GDI+ reads
    }
    GdipDisposeImage(probe);
    if let Some(d) = dst.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if std::fs::copy(&src, &dst).is_err() {
        return false;
    }
    reload();
    true
}

/// Draws the logo centred on (`cx`, `mid`). `t` is the size of one tile of the Windows logo (it grows on hover and shrinks
/// on a click, so every model follows it); `tint` the four tile colours, the lit one first.
pub(crate) unsafe fn draw(dc: HDC, cx: i32, mid: i32, t: i32, tint: [u32; 4]) {
    let g = sc(1).max(1);
    let span = 2 * t + 2 * g; // the 2 x 2 block of the Windows logo
    let (x0, y0) = (cx - span / 2, mid - span / 2);
    let white = rgb(255, 255, 255);
    let block = |l: i32, tp: i32, w: i32, h: i32, c: u32, rad: i32| fill(dc, RECT { left: l, top: tp, right: l + w, bottom: tp + h }, c, rad);
    let quad = [(-1, -1), (0, -1), (-1, 0), (0, 0)];
    let tile_at = |dx: i32, dy: i32| (cx + if dx < 0 { -t - g } else { g }, mid + if dy < 0 { -t - g } else { g });
    let mut m = model();
    if m == OWN {
        let img = own_image();
        if img.is_null() {
            m = 0; // nothing picked yet (or the copy is gone): the Windows tiles
        } else {
            let (mut iw, mut ih) = (0u32, 0u32);
            GdipGetImageWidth(img, &mut iw);
            GdipGetImageHeight(img, &mut ih);
            if iw == 0 || ih == 0 {
                return;
            }
            let bx = span + sc(2); // the box the picture is fitted in, its proportions kept
            let (w, h) = if iw >= ih { (bx, (bx as i64 * ih as i64 / iw as i64) as i32) } else { ((bx as i64 * iw as i64 / ih as i64) as i32, bx) };
            let mut gr: *mut GpGraphics = null_mut();
            if GdipCreateFromHDC(dc, &mut gr) == 0 && !gr.is_null() {
                GdipSetInterpolationMode(gr, InterpolationModeHighQualityBicubic);
                GdipSetPixelOffsetMode(gr, PixelOffsetModeHalf);
                GdipDrawImageRectI(gr, img, cx - w / 2, mid - h / 2, w, h);
                GdipDeleteGraphics(gr);
            }
            return;
        }
    }
    match m {
        1 => {
            // four tiles, each fading from its colour to a lighter one
            for (k, (dx, dy)) in quad.into_iter().enumerate() {
                let (px, py) = tile_at(dx, dy);
                gfill(dc, px, py, t, t, mix(tint[k], white, 0.45), tint[k], Shape::Round(sc(5) as f32));
            }
        }
        2 => {
            // a glass ball: the gradient, a small bright reflection top left
            let b = span + sc(2);
            gfill(dc, cx - b / 2, mid - b / 2, b, b, mix(tint[0], white, 0.55), mix(tint[3], rgb(0, 0, 0), 0.25), Shape::Round(b as f32));
            let d = b / 3;
            gfill(dc, cx - b / 4 - d / 2, mid - b / 4 - d / 2, d, d, mix(white, tint[0], 0.1), mix(tint[0], white, 0.4), Shape::Round(d as f32));
        }
        3 => {
            // an app icon: a rounded square, the four tiles of the Windows logo in white on it
            let b = span + sc(4);
            gfill(dc, cx - b / 2, mid - b / 2, b, b, mix(tint[0], white, 0.25), mix(tint[3], rgb(0, 0, 0), 0.3), Shape::Round(sc(8) as f32));
            let s = (b / 2 - sc(4)).max(2);
            let gap = g;
            for (dx, dy) in quad {
                let (px, py) = (cx + if dx < 0 { -s - gap } else { gap }, mid + if dy < 0 { -s - gap } else { gap });
                block(px, py, s, s, white, sc(2));
            }
        }
        4 => {
            // a 3 x 3 grid of dots, the middle one lit
            let d = ((span - 2 * g * 2) / 3).max(2);
            let step = d + g * 2;
            let o = cx - (3 * d + 2 * g * 2) / 2;
            let oy = mid - (3 * d + 2 * g * 2) / 2;
            for r in 0..3 {
                for c in 0..3 {
                    let col = if r == 1 && c == 1 { tint[0] } else { tint[3] };
                    block(o + c * step, oy + r * step, d, d, col, d);
                }
            }
        }
        5 => {
            let bh = (span / 5).max(sc(2));
            let gap = ((span - 3 * bh) / 2).max(1);
            for i in 0..3 {
                block(x0, y0 + i * (bh + gap), span, bh, if i == 0 { tint[0] } else { tint[3] }, bh);
            }
        }
        6 => {
            // a flower: four petals round a small heart
            let d = (span * 2 / 5).max(2);
            let r = span / 2 - d / 2;
            for (k, (dx, dy)) in [(0, -1), (-1, 0), (1, 0), (0, 1)].into_iter().enumerate() {
                gfill(dc, cx + dx * r - d / 2, mid + dy * r - d / 2, d, d, mix(tint[k], white, 0.4), tint[k], Shape::Round(d as f32));
            }
            let h = (d / 2).max(2);
            block(cx - h / 2, mid - h / 2, h, h, tint[3], h);
        }
        7 => {
            // the Windows tiles turned a quarter: four small diamonds in a big one
            let d = span / 2 + g;
            let o = span / 4;
            for (k, (dx, dy)) in [(0, -1), (-1, 0), (1, 0), (0, 1)].into_iter().enumerate() {
                gfill(dc, cx + dx * o - d / 2, mid + dy * o - d / 2, d, d, mix(tint[k], white, 0.35), tint[k], Shape::Diamond);
            }
        }
        _ => {
            let rad = sc(3);
            for (k, (dx, dy)) in quad.into_iter().enumerate() {
                let (px, py) = tile_at(dx, dy);
                block(px, py, t, t, tint[k], rad);
            }
        }
    }
}
