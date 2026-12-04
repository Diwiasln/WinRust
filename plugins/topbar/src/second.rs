//! topbar: a bar on every other monitor (#124), like Windows 11's: Start, the same pins and windows, the clock. The tray and
//! the system group stay on the primary one.
//! shortcut: always horizontal (a side bar or the dock is a plain strip here), the primary monitor's scale, no tooltips,
//! previews or app menus; a button with several windows steps through them.
use super::*;
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HMONITOR};

thread_local! {
    static BARS: RefCell<Vec<(HWND, [i32; 4])>> = const { RefCell::new(Vec::new()) }; // window and its monitor (l, t, r, b)
    static HOT: Cell<(HWND, i32)> = const { Cell::new((null_mut(), NONE)) };
    /// A button held with the left button: (its key, where the press was, whether it has moved far enough to be a drag).
    static DRAG: RefCell<Option<(DragButton, i32, bool)>> = const { RefCell::new(None) };
}

fn off_marker() -> PathBuf {
    appdata_file("topbar-primary-only.txt")
}

pub(crate) fn enabled() -> bool {
    !off_marker().exists()
}

pub(crate) fn set_enabled(on: bool) {
    let _ = if on { std::fs::remove_file(off_marker()) } else { std::fs::write(off_marker(), "1") };
    if !on {
        for &t in unsafe { tray() }.iter().skip(1) {
            unsafe { ShowWindow(t, SW_SHOWNA) }; // our bars go: explorer's own come back on those monitors
        }
    }
}

fn bars() -> Vec<(HWND, [i32; 4])> {
    BARS.with_borrow(|b| b.clone())
}

fn rect([left, top, right, bottom]: [i32; 4]) -> RECT {
    RECT { left, top, right, bottom }
}

/// Every monitor but the primary one.
pub unsafe fn others() -> Vec<[i32; 4]> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(m, &mut mi) != 0 && mi.dwFlags & 1 == 0 {
            // MONITORINFOF_PRIMARY
            let r = mi.rcMonitor;
            (*(lp as *mut Vec<[i32; 4]>)).push([r.left, r.top, r.right, r.bottom]);
        }
        1
    }
    let mut v: Vec<[i32; 4]> = Vec::new();
    EnumDisplayMonitors(null_mut(), null(), Some(each), &mut v as *mut _ as LPARAM);
    v
}

fn height() -> i32 {
    if vert() { sc(BAR_H) } else { bar_h() }
}

/// The bar's rectangle on a monitor.
fn bar_rect(m: [i32; 4], h: i32, top: bool) -> [i32; 4] {
    if top { [m[0], m[1], m[2], m[1] + h] } else { [m[0], m[3] - h, m[2], m[3]] }
}

/// What stays for maximized windows when the bar takes `strip` pixels.
fn work(m: [i32; 4], strip: i32, top: bool) -> [i32; 4] {
    if top { [m[0], m[1] + strip, m[2], m[3]] } else { [m[0], m[1], m[2], m[3] - strip] }
}

/// Creates, moves or removes the bars to match the monitors and settings. Called whenever the main bar is placed.
pub(crate) unsafe fn sync() {
    let want = if enabled() { others() } else { Vec::new() };
    if bars().iter().map(|b| b.1).ne(want.iter().copied()) {
        release();
        let hi = GetModuleHandleW(null());
        let class = wide("topbar_second");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() });
        let made = want.iter().map(|&m| (CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, m[0], m[1], 1, 1, null_mut(), null_mut(), hi, null()), m)).collect();
        BARS.set(made);
    }
    for (w, m) in bars() {
        apply_opacity(w);
        let b = bar_rect(m, height(), at_top());
        SetWindowPos(w, HWND_TOPMOST, b[0], b[1], b[2] - b[0], b[3] - b[1], SWP_NOACTIVATE);
        set_work_area(rect(work(m, if i18n::style::autohide() { 0 } else { height() }, at_top())));
        InvalidateRect(w, null(), 0);
    }
    update(BAR.load(Relaxed) as HWND);
}

/// Hidden under a fullscreen window of its monitor, and with auto-hide while the pointer is away.
pub(crate) unsafe fn update(main: HWND) {
    let list = bars();
    if list.is_empty() {
        return;
    }
    let covered = fg_covers(main).map(|m| [m.left, m.top, m.right, m.bottom]);
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    for (w, m) in list {
        let shown = IsWindowVisible(w) != 0;
        let b = bar_rect(m, height(), at_top());
        let edge = if at_top() { pt.y <= m[1] } else { pt.y >= m[3] - 1 };
        let over = pt.x >= b[0] && pt.x < b[2] && (edge || (shown && pt.y >= b[1] && pt.y < b[3]));
        let show = covered != Some(m) && (!i18n::style::autohide() || over || fly::any_open());
        if show != shown {
            if show {
                SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            } else {
                ShowWindow(w, SW_HIDE);
            }
        }
    }
}

/// Opacity and blur of every bar, and a repaint (after the colours page changed them).
pub(crate) unsafe fn restyle() {
    for (w, _) in bars() {
        apply_opacity(w);
        InvalidateRect(w, null(), 0);
    }
}

pub(crate) unsafe fn invalidate() {
    for (w, _) in bars() {
        InvalidateRect(w, null(), 0);
    }
}

/// Removes the bars and gives their strips back.
pub(crate) unsafe fn release() {
    for (w, _) in BARS.take() {
        DestroyWindow(w);
    }
    glass::forget_accents();
    restore_work_areas();
}

/// Also for `--restore`: a killed bar's strips are still reserved.
pub(crate) unsafe fn restore_work_areas() {
    for m in others() {
        set_work_area(rect(m));
    }
}

/// (left of the first button, button width) for `n` buttons on a bar `w` wide with `side` kept free at both ends.
fn row(w: i32, n: i32, gap: i32, max: i32, side: i32, left: bool) -> (i32, i32) {
    let n = n.max(1);
    let room = w - 2 * side;
    let bw = ((room + gap) / n - gap).clamp(max / 3, max);
    let used = n * (bw + gap) - gap;
    (if left { gap } else { ((w - used) / 2).max(gap) }, bw)
}

fn clock_w() -> i32 {
    sc(96)
}

/// The buttons this bar shows: everything on the primary bar's list, or with "each bar shows its own monitor's windows" only
/// what is on this monitor.
unsafe fn view(hwnd: HWND) -> Vec<Btn> {
    let mon = BARS.with_borrow(|b| b.iter().find(|b| b.0 == hwnd).map(|b| b.1));
    match mon {
        Some(m) if opt(Opt::PerMonitor) != 0 => {
            let at = POINT { x: (m[0] + m[2]) / 2, y: (m[1] + m[3]) / 2 };
            let mon = windows_sys::Win32::Graphics::Gdi::MonitorFromPoint(at, 2); // MONITOR_DEFAULTTONEAREST
            // a pin with no window on this monitor stays on the primary bar only
            ALL_BTNS.with_borrow(|a| on_monitor(a, mon)).into_iter().enumerate().filter(|(i, b)| *i == 0 || !b.wins.is_empty()).map(|(_, b)| b).collect()
        }
        _ => BTNS.with_borrow(|b| b.clone()),
    }
}

unsafe fn geometry(hwnd: HWND, width: i32) -> (i32, i32, i32) {
    let n = view(hwnd).len() as i32;
    let (x0, bw) = row(width, n, sc(4), sc(44), clock_w(), i18n::style::align_left());
    (x0, bw, n)
}

/// The button a drag at `x` is over: gaps and the ends count for the nearest one, Start (0) never.
unsafe fn slot(w: HWND, x: i32) -> Option<DragButton> {
    let mut r: RECT = zeroed();
    GetClientRect(w, &mut r);
    let (x0, bw, n) = geometry(w, r.right);
    if n <= 1 {
        return None;
    }
    let i = ((x - x0 + sc(2)) / (bw + sc(4))).clamp(1, n - 1);
    view(w).get(i as usize).and_then(key_for_button)
}

/// CLOCK, a button index (0 = Start) or NONE.
unsafe fn hit(w: HWND, x: i32) -> i32 {
    let mut r: RECT = zeroed();
    GetClientRect(w, &mut r);
    if x >= r.right - clock_w() {
        return CLOCK;
    }
    let (x0, bw, n) = geometry(w, r.right);
    let (d, step) = (x - x0, bw + sc(4));
    if d < 0 || d % step >= bw || d / step >= n { NONE } else { d / step }
}

thread_local! {
    static SEC_BUF: Cell<(HDC, HBITMAP, i32, i32)> = const { Cell::new((null_mut(), null_mut(), 0, 0)) };
}

unsafe fn sec_buf(wdc: HDC, w: i32, h: i32) -> HDC {
    let (mut dc, mut bmp, bw, bh) = SEC_BUF.get();
    if !dc.is_null() && bw == w && bh == h {
        return dc;
    }
    if dc.is_null() {
        dc = CreateCompatibleDC(wdc);
    }
    if !bmp.is_null() {
        DeleteObject(bmp);
    }
    bmp = CreateCompatibleBitmap(wdc, w, h);
    SelectObject(dc, bmp);
    SEC_BUF.set((dc, bmp, w, h));
    dc
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    // with the blur: painted where the pixels can be reached (glass.rs), like the main bar
    let glass = if glass::blur_on() { glass::dib(wdc, cr.right, cr.bottom) } else { None };
    let (dc, glass_old) = match glass {
        Some((b, _)) => {
            let d = CreateCompatibleDC(wdc);
            (d, SelectObject(d, b))
        }
        None => (sec_buf(wdc, cr.right, cr.bottom), null_mut()),
    };
    SetBkMode(dc, TRANSPARENT as i32);
    let [f_txt, f_small, _, f_bold] = bar_fonts();
    let of = SelectObject(dc, f_txt);
    fill(dc, cr, pal().bg, 0);
    let edge = if at_top() { cr.bottom - 1 } else { 0 };
    fill(dc, RECT { left: 0, top: edge, right: cr.right, bottom: edge + 1 }, pal().line, 0);
    let px_count = (cr.right * cr.bottom).max(0) as usize;
    if let Some((_, px)) = glass {
        let p = pal();
        glass::remember_backdrop(px, px_count, key_of((cr.right, cr.bottom, at_top(), p.bg, p.line, 2u8)));
    }

    let (top, bot) = (sc(4), cr.bottom - sc(4));
    let mid = (top + bot) / 2;
    let hot = if HOT.get().0 == hwnd { HOT.get().1 } else { NONE };
    let fg = GetForegroundWindow();
    let (x0, bw, _) = geometry(hwnd, cr.right);
    let view = view(hwnd);
    {
        let btns = &view;
        for (i, b) in btns.iter().enumerate() {
            let x = x0 + i as i32 * (bw + sc(4));
            let r = RECT { left: x, top, right: x + bw, bottom: bot };
            let act = b.wins.contains(&fg);
            let att = !act && FLASH.with_borrow(|f| b.wins.iter().any(|w| f.contains(w)));
            if att {
                fill(dc, r, mix(pal().bg, pal().accent, 0.4), sc(8));
            } else if act {
                fill(dc, r, mix(pal().active, pal().accent, 0.12), sc(8));
            } else if hot == i as i32 {
                fill(dc, r, pal().hover, sc(8));
            }
            if i == 0 {
                logo::draw(dc, (r.left + r.right) / 2, mid, sc(8), [pal().accent; 4]);
                continue;
            }
            let ic = match b.pin {
                Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                None => b.icon,
            };
            let ic = if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic };
            let isz = icon_px().min(bw - sc(6));
            if !ic.is_null() {
                DrawIconEx(dc, x + (bw - isz) / 2, mid - isz / 2 - sc(2), ic, isz, isz, 0, null_mut(), DI_NORMAL);
            }
            if !b.wins.is_empty() {
                let pw = if act { sc(18) } else { sc(6) };
                fill(dc, RECT { left: x + (bw - pw) / 2, top: bot - sc(4), right: x + (bw + pw) / 2, bottom: bot - sc(1) }, if act || att { pal().accent } else { pal().dim }, sc(3));
            }
        }
    }

    let cb = RECT { left: cr.right - clock_w(), top, right: cr.right - sc(6), bottom: bot };
    if hot == CLOCK {
        fill(dc, cb, pal().hover, sc(8));
    }
    let (tm, dt) = clock_texts();
    SelectObject(dc, f_bold);
    text(dc, &tm, RECT { bottom: mid + sc(1), ..cb }, pal().text, DT_CENTER);
    SelectObject(dc, f_small);
    text(dc, &dt, RECT { top: mid - sc(1), ..cb }, mix(pal().dim, pal().text, 0.35), DT_CENTER);

    if let Some((_, px)) = glass {
        glass::finish(px, px_count, (255 * i18n::style::bar_opacity() as u32 / 100) as u8);
    }
    BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, of);
    if let Some((b, _)) = glass {
        SelectObject(dc, glass_old);
        DeleteObject(b);
        DeleteDC(dc);
    }
    EndPaint(hwnd, &ps);
}

/// Start and the calendar open next to this bar instead of the primary one.
unsafe fn panel(hwnd: HWND, kind: fly::Kind) {
    fly::toggle_click(kind);
    let mut b: RECT = zeroed();
    GetWindowRect(hwnd, &mut b);
    fly::move_to_bar(kind, b, at_top());
}

unsafe fn press_button(hwnd: HWND, i: i32, msg: u32) {
    match i {
        CLOCK if msg == WM_LBUTTONDOWN => panel(hwnd, fly::Kind::Cal),
        0 if msg == WM_LBUTTONDOWN => panel(hwnd, fly::Kind::Start),
        1.. => {
            let b = view(hwnd).get(i as usize).cloned();
            let wins = b.as_ref().map(|b| b.wins.clone()).unwrap_or_default();
            if opt(Opt::PerMonitor) != 0 {
                // this bar's own list: the button's index is not the primary bar's
                let fg = GetForegroundWindow();
                match (msg, wins.first()) {
                    (WM_LBUTTONDOWN, None) => {
                        if let Some(l) = b.and_then(|b| b.pin).and_then(|p| PINS.with_borrow(|p2| p2.get(p).map(|x| x.lnk.clone()))) {
                            open(&l);
                        }
                    }
                    (WM_MBUTTONDOWN, Some(&w)) => close_window(w),
                    (WM_LBUTTONDOWN, Some(&w)) if wins.len() == 1 => {
                        if w == fg && IsIconic(fg) == 0 {
                            note_minimize(fg);
                            ShowWindow(fg, SW_MINIMIZE);
                        } else {
                            bring(w);
                        }
                    }
                    (WM_LBUTTONDOWN, Some(_)) => {
                        let w = wins[wins.iter().position(|&w| w == fg).map_or(0, |a| (a + 1) % wins.len())];
                        bring(w);
                    }
                    _ => {}
                }
                return;
            }
            let at = wins.iter().position(|&w| w == GetForegroundWindow());
            match msg {
                // several windows: the next one each click (the list menu belongs to the primary bar)
                WM_LBUTTONDOWN if wins.len() > 1 => {
                    let w = wins[at.map_or(0, |a| (a + 1) % wins.len())];
                    if IsIconic(w) != 0 {
                        ShowWindow(w, SW_RESTORE);
                    }
                    SetForegroundWindow(w);
                }
                WM_LBUTTONDOWN => click(i, true, false),
                WM_MBUTTONDOWN => click(i, false, true),
                _ => {}
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xffff) as i16 as i32;
    match msg {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE if DRAG.with_borrow(|d| d.is_some()) => {
            // a held button follows the pointer along the bar, like on the primary one
            let from = DRAG.with_borrow_mut(|d| d.as_mut().and_then(|d| {
                if (x - d.1).abs() >= sc(4) { d.2 = true; }
                d.2.then(|| d.0.clone())
            }));
            if let (Some(from), Some(to)) = (from, slot(hwnd, x)) {
                reorder_buttons(from, to);
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_LBUTTONUP => {
            if let Some((key, _, moved)) = DRAG.take() {
                ReleaseCapture();
                if moved {
                    save_button_order();
                } else {
                    let i = hit(hwnd, x);
                    if i >= 1 && view(hwnd).get(i as usize).and_then(key_for_button).as_ref() == Some(&key) {
                        press_button(hwnd, i, WM_LBUTTONDOWN);
                    }
                }
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_CAPTURECHANGED => {
            if DRAG.take().is_some_and(|d| d.2) {
                save_button_order();
            }
        }
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            let now = (hwnd, hit(hwnd, x));
            if HOT.replace(now) != now {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            HOT.set((null_mut(), NONE));
            InvalidateRect(hwnd, null(), 0);
        }
        WM_RBUTTONDOWN => {
            // the app menu of the button under the pointer, hung over this bar
            let i = hit(hwnd, x);
            if let Some(b) = (i >= 1).then(|| view(hwnd).get(i as usize).cloned()).flatten() {
                let (x0, bw, _) = geometry(hwnd, {
                    let mut r: RECT = zeroed();
                    GetClientRect(hwnd, &mut r);
                    r.right
                });
                let mut bar: RECT = zeroed();
                GetWindowRect(hwnd, &mut bar);
                app_menu_of(b, 0);
                fly::move_menu_to(bar, at_top(), bar.left + x0 + i * (bw + sc(4)) + bw / 2);
            }
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONDOWN if hit(hwnd, x) >= 1 => {
            // acts on release, so that the press can turn into a drag
            let i = hit(hwnd, x);
            match view(hwnd).get(i as usize).and_then(key_for_button) {
                Some(key) => {
                    DRAG.set(Some((key, x, false)));
                    SetCapture(hwnd);
                }
                None => press_button(hwnd, i, msg),
            }
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            press_button(hwnd, hit(hwnd, x), msg);
            InvalidateRect(hwnd, null(), 0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_at_the_monitors_edge() {
        let m = [1920, -200, 3840, 880]; // right of the primary, higher up
        assert_eq!(bar_rect(m, 40, false), [1920, 840, 3840, 880]);
        assert_eq!(bar_rect(m, 40, true), [1920, -200, 3840, -160]);
        assert_eq!(work(m, 40, false), [1920, -200, 3840, 840]);
        assert_eq!(work(m, 0, true), m); // auto-hide reserves nothing
    }

    #[test]
    fn buttons_centered_and_shrinking() {
        assert_eq!(row(1000, 3, 4, 44, 96, false), (430, 44));
        assert_eq!(row(1000, 3, 4, 44, 96, true), (4, 44));
        let (x0, bw) = row(1000, 40, 4, 44, 96, false);
        assert!(bw < 44 && x0 >= 96 && x0 + 40 * (bw + 4) <= 1000 - 96 + 4);
    }
}
