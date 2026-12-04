//! Win+V without Explorer (#171): the bar listens to the clipboard and keeps the last texts copied; Win+V lists them in a menu
//! and the picked one is put back on the clipboard and pasted into the window that had the focus. Text and pictures (a picture is kept as its DIB bytes), in memory only:
//! nothing is written to disk, and copies a password manager marks as private are not kept.
use std::cell::RefCell;
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const MAX: usize = 25;
const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const MAX_IMAGES: usize = 8;
const MAX_IMAGE_BYTES: usize = 64 << 20;

#[link(name = "urlmon")]
unsafe extern "system" {
    fn URLDownloadToFileW(caller: *mut core::ffi::c_void, url: *const u16, file: *const u16, reserved: u32, cb: *mut core::ffi::c_void) -> i32;
}

/// Animated pictures fetched for the history: address -> the .gif file in %TEMP%\winrust-clip. A browser's "copy image" puts
/// one still frame on the clipboard and the picture's address beside it; the file is what pastes animated.
static GIFS: std::sync::Mutex<Vec<(String, std::path::PathBuf)>> = std::sync::Mutex::new(Vec::new());

fn gif_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("winrust-clip")
}

/// The address of the picture in a clipboard "HTML Format" block, when it is a .gif over https.
fn gif_url(html: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(html);
    let at = s.find("<img ")?;
    let rest = &s[at..];
    let src = &rest[rest.find("src=\"")? + 5..];
    let url = src[..src.find('"')?].replace("&amp;", "&");
    let path = url.split(['?', '#']).next().unwrap_or("").to_lowercase();
    (url.starts_with("https://") && path.ends_with(".gif")).then_some(url)
}

/// A safe file name for the picture at `url`: its last path part, letters, digits, '-', '_' and '.' only.
fn gif_name(url: &str) -> String {
    let last = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("");
    let clean: String = last.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
    if clean.len() > 4 { clean } else { "picture.gif".to_string() }
}

/// Fetches the picture off the UI thread; kept only when it really is a GIF and not huge.
fn fetch_gif(url: String) {
    if GIFS.lock().unwrap().iter().any(|g| g.0 == url) {
        return;
    }
    std::thread::spawn(move || {
        let n = GIFS.lock().unwrap().len();
        let dir = gif_dir().join(n.to_string());
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(gif_name(&url));
        let (u, f): (Vec<u16>, Vec<u16>) = (url.encode_utf16().chain([0]).collect(), file.to_string_lossy().encode_utf16().chain([0]).collect());
        let ok = unsafe { URLDownloadToFileW(std::ptr::null_mut(), u.as_ptr(), f.as_ptr(), 0, std::ptr::null_mut()) } == 0;
        let good = ok && std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_IMAGE_BYTES as u64) && {
            use std::io::Read;
            let mut head = [0u8; 4];
            std::fs::File::open(&file).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"GIF8"
        };
        if good {
            GIFS.lock().unwrap().push((url, file));
        } else {
            let _ = std::fs::remove_file(&file);
        }
    });
}

/// CF_HDROP bytes for one file.
fn drop_of(file: &std::path::Path) -> Vec<u8> {
    let mut b = vec![20u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
    b.extend(file.to_string_lossy().encode_utf16().chain([0, 0]).flat_map(|c| c.to_le_bytes()));
    b
}

/// One thing copied: text, or a picture as the bytes of a CF_DIB.
#[derive(Clone, PartialEq)]
pub enum Entry {
    Text(String),
    /// The DIB, and what else the app put beside it (PNG, the HTML with the picture's address, GIF): an animated picture
    /// lives in those, the DIB is one still frame.
    Image(std::rc::Rc<Vec<u8>>, std::rc::Rc<Vec<(u32, Vec<u8>)>>),
    /// Files copied in a file manager (the CF_HDROP bytes) and their names.
    Files(std::rc::Rc<Vec<u8>>, String),
}

const CF_HDROP: u32 = 15;

/// The bytes of one clipboard format (the clipboard is open).
unsafe fn read(f: u32) -> Option<Vec<u8>> {
    if IsClipboardFormatAvailable(f) == 0 {
        return None;
    }
    let h = GetClipboardData(f);
    if h.is_null() {
        return None;
    }
    let n = GlobalSize(h as _);
    let p = GlobalLock(h as _) as *const u8;
    if p.is_null() {
        return None;
    }
    let v = (n > 0 && n <= MAX_IMAGE_BYTES).then(|| std::slice::from_raw_parts(p, n).to_vec());
    GlobalUnlock(h as _);
    v
}

/// Puts `b` on the (open, emptied) clipboard as format `f`.
unsafe fn write(f: u32, b: &[u8]) -> bool {
    let g = GlobalAlloc(GMEM_MOVEABLE, b.len());
    if g.is_null() {
        return false;
    }
    let p = GlobalLock(g) as *mut u8;
    std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
    GlobalUnlock(g);
    let ok = !SetClipboardData(f, g as _).is_null(); // the clipboard owns the memory from here on
    if !ok {
        GlobalFree(g);
    }
    ok
}

/// The file names in a CF_HDROP block (DROPFILES: the offset of the list, ..., wide flag; names end with 0, the list with 00).
fn drop_names(b: &[u8]) -> Vec<String> {
    let at = |o: usize| b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
    let (start, wide) = (at(0) as usize, at(16) != 0);
    let Some(list) = b.get(start..) else { return vec![] };
    let full: Vec<String> = if wide {
        let w: Vec<u16> = list.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        w.split(|&c| c == 0).take_while(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    } else {
        list.split(|&c| c == 0).take_while(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect()
    };
    full.iter().map(|p| p.rsplit('\\').next().unwrap_or(p).to_string()).collect()
}

thread_local! {
    static HIST: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

/// Starts listening (WM_CLIPBOARDUPDATE comes to `bar`).
pub unsafe fn init(bar: HWND) {
    AddClipboardFormatListener(bar);
    let _ = std::fs::remove_dir_all(gif_dir()); // the last run's fetched pictures
}

/// The newest copy goes on top; a repeat moves up instead of appearing twice.
pub fn push(v: &mut Vec<Entry>, e: Entry) {
    match &e {
        Entry::Text(s) if s.trim().is_empty() => return,
        Entry::Image(b, _) if b.is_empty() => return,
        _ => {}
    }
    v.retain(|x| *x != e);
    v.insert(0, e);
    v.truncate(MAX);
    // pictures are big: only the newest few stay
    let mut seen = 0;
    v.retain(|x| match x {
        Entry::Image(..) => {
            seen += 1;
            seen <= MAX_IMAGES
        }
        _ => true,
    });
}

fn format(name: &str) -> u32 {
    let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe { RegisterClipboardFormatW(w.as_ptr()) }
}

/// WM_CLIPBOARDUPDATE: keeps the new text, unless the copying app asked clipboard history not to keep it.
pub unsafe fn on_update(bar: HWND) {
    let private = ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "Clipboard Viewer Ignore"].iter().any(|f| IsClipboardFormatAvailable(format(f)) != 0);
    let text = IsClipboardFormatAvailable(CF_UNICODETEXT) != 0;
    let files = IsClipboardFormatAvailable(CF_HDROP) != 0;
    if private || (!text && !files && IsClipboardFormatAvailable(CF_DIB) == 0) || OpenClipboard(bar) == 0 {
        return;
    }
    let mut s = None;
    if files {
        // copied files (a .gif from a folder): pasted back as the files themselves
        let e = read(CF_HDROP).map(|b| { let n = drop_names(&b); Entry::Files(std::rc::Rc::new(b), n.join(", ")) });
        CloseClipboard();
        if let Some(e) = e {
            HIST.with_borrow_mut(|v| push(v, e));
        }
        return;
    }
    if !text {
        // a picture only (a copied cell or web text also brings a bitmap: that case keeps the text)
        let h = GetClipboardData(CF_DIB);
        if !h.is_null() {
            let n = GlobalSize(h as _);
            let p = GlobalLock(h as _) as *const u8;
            if !p.is_null() && n > 0 && n <= MAX_IMAGE_BYTES {
                let extra: Vec<(u32, Vec<u8>)> = ["PNG", "HTML Format", "GIF", "image/gif"].iter().map(|n| format(n)).filter_map(|f| read(f).map(|b| (f, b))).collect();
                if let Some(url) = extra.iter().find(|x| x.0 == format("HTML Format")).and_then(|x| gif_url(&x.1)) {
                    fetch_gif(url); // the animated file, for when this entry is pasted
                }
                s = Some(Entry::Image(std::rc::Rc::new(std::slice::from_raw_parts(p, n).to_vec()), std::rc::Rc::new(extra)));
            }
            if !p.is_null() {
                GlobalUnlock(h as _);
            }
        }
        CloseClipboard();
        if let Some(e) = s {
            HIST.with_borrow_mut(|v| push(v, e));
        }
        return;
    }
    let h = GetClipboardData(CF_UNICODETEXT);
    if !h.is_null() {
        let p = GlobalLock(h as _) as *const u16;
        if !p.is_null() {
            let n = (0..GlobalSize(h as _) / 2).take_while(|&i| *p.add(i) != 0).count();
            s = Some(Entry::Text(String::from_utf16_lossy(std::slice::from_raw_parts(p, n))));
            GlobalUnlock(h as _);
        }
    }
    CloseClipboard();
    if let Some(e) = s {
        HIST.with_borrow_mut(|v| push(v, e));
    }
}

unsafe fn set_text(bar: HWND, s: &str) -> bool {
    let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
    let g = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
    if g.is_null() {
        return false;
    }
    let p = GlobalLock(g) as *mut u16;
    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
    GlobalUnlock(g);
    if OpenClipboard(bar) == 0 {
        GlobalFree(g);
        return false;
    }
    EmptyClipboard();
    let ok = !SetClipboardData(CF_UNICODETEXT, g as _).is_null(); // the clipboard owns the memory from here on
    CloseClipboard();
    if !ok {
        GlobalFree(g);
    }
    ok
}

/// Several formats at once: (format, bytes).
unsafe fn set_formats(bar: HWND, all: &[(u32, &[u8])]) -> bool {
    if OpenClipboard(bar) == 0 {
        return false;
    }
    EmptyClipboard();
    let mut ok = false;
    for (f, b) in all {
        ok |= write(*f, b);
    }
    CloseClipboard();
    ok
}

/// The menu line of a picture: its size, from the BITMAPINFOHEADER (width, height, bit count).
fn image_label(b: &[u8]) -> String {
    let rd = |o: usize| b.get(o..o + 4).map(|x| i32::from_le_bytes([x[0], x[1], x[2], x[3]])).unwrap_or(0);
    format!("{} {}×{}", winrust_common::t!("Картинка", "Image", ja: "画像", pt: "Imagem", zh: "图片", tr: "Görsel"), rd(4), rd(8).abs())
}

/// One line of the menu: the text on one line, cut to a readable length.
fn label(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 60 { format!("{}…", one.chars().take(60).collect::<String>()) } else { one }
}

/// Where the text caret of the window in front is, in screen px: the system caret first, then what the app tells
/// accessibility (browsers and Electron apps draw their own caret). None: no text box has the focus.
unsafe fn caret_rect() -> Option<RECT> {
    let mut gi: GUITHREADINFO = std::mem::zeroed();
    gi.cbSize = size_of::<GUITHREADINFO>() as u32;
    let tid = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
    if GetGUIThreadInfo(tid, &mut gi) == 0 {
        return None;
    }
    if !gi.hwndCaret.is_null() {
        let (mut a, mut b) = (POINT { x: gi.rcCaret.left, y: gi.rcCaret.top }, POINT { x: gi.rcCaret.right, y: gi.rcCaret.bottom });
        windows_sys::Win32::Graphics::Gdi::ClientToScreen(gi.hwndCaret, &mut a);
        windows_sys::Win32::Graphics::Gdi::ClientToScreen(gi.hwndCaret, &mut b);
        return Some(RECT { left: a.x, top: a.y, right: b.x, bottom: b.y });
    }
    if gi.hwndFocus.is_null() {
        return None;
    }
    use windows::Win32::{Foundation::HWND as WH, System::Variant::VARIANT, UI::Accessibility::{AccessibleObjectFromWindow, IAccessible}};
    use windows::core::Interface;
    let mut acc: Option<IAccessible> = None;
    AccessibleObjectFromWindow(WH(gi.hwndFocus as _), 0xFFFF_FFF8, &IAccessible::IID, &mut acc as *mut _ as *mut _).ok()?; // OBJID_CARET
    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
    acc?.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(0i32)).ok()?;
    (h > 0 && (x != 0 || y != 0)).then_some(RECT { left: x, top: y, right: x + w, bottom: y + h })
}

/// Win+V: the history as a menu at the middle of the bar; the pick is pasted into the window that was in front.
pub unsafe fn show(bar: HWND, cx: i32) {
    let target = GetForegroundWindow();
    let caret = caret_rect(); // asked before the menu opens: it may take the focus state with it
    let v = HIST.with_borrow(|v| v.clone());
    if v.is_empty() {
        let items = vec![crate::fly::MItem::new(winrust_common::t!("Буфер обмена пуст: скопируйте текст", "The clipboard history is empty: copy some text", ja: "クリップボードの履歴は空です。テキストをコピーしてください", pt: "O histórico da área de transferência está vazio: copie um texto", zh: "剪贴板历史为空：请复制一些文本", tr: "Pano geçmişi boş: biraz metin kopyalayın"))];
        crate::fly::menu(cx, None, items, |_| {});
        if let Some(c) = caret { crate::fly::move_menu_at(c); }
        return;
    }
    let mut items: Vec<crate::fly::MItem> = v.iter().map(|e| match e {
        Entry::Text(s) => crate::fly::MItem::new(label(s)),
        Entry::Image(b, _) => crate::fly::MItem::new(image_label(b)).thumb(b.clone()),
        Entry::Files(_, names) => crate::fly::MItem::new(label(&format!("{}: {names}", winrust_common::t!("Файлы", "Files", ja: "ファイル", pt: "Arquivos", zh: "文件", tr: "Dosya")))),
    }).collect();
    items.push(crate::fly::MItem::new(winrust_common::t!("Очистить всё", "Clear all", ja: "すべてクリア", pt: "Limpar tudo", zh: "全部清除", tr: "Tümünü temizle")).sep());
    let bar = bar as usize;
    crate::fly::menu(cx, None, items, move |i| {
        let Some(e) = v.get(i) else {
            return HIST.with_borrow_mut(|h| h.clear());
        };
        let ok = match e {
            Entry::Text(s) => set_text(bar as HWND, s),
            Entry::Image(b, extra) => {
                // an animated picture that was fetched goes as its file (what chats take as a GIF), the still frame beside it
                let gif = extra.iter().find(|x| x.0 == format("HTML Format")).and_then(|x| gif_url(&x.1)).and_then(|u| GIFS.lock().unwrap().iter().find(|g| g.0 == u).map(|g| g.1.clone())).filter(|f| f.is_file()).map(|f| drop_of(&f));
                let mut all: Vec<(u32, &[u8])> = vec![(CF_DIB, b.as_slice())];
                match &gif {
                    Some(d) => all.insert(0, (CF_HDROP, d.as_slice())),
                    None => all.extend(extra.iter().map(|(f, x)| (*f, x.as_slice()))),
                }
                set_formats(bar as HWND, &all)
            }
            Entry::Files(b, _) => set_formats(bar as HWND, &[(CF_HDROP, b.as_slice())]),
        };
        if ok && !target.is_null() {
            crate::force_fg(target);
            crate::keys(&[VK_CONTROL, b'V' as u16]);
        }
    });
    // typing somewhere: the list opens right above the caret instead of over the bar
    if let Some(c) = caret { crate::fly::move_menu_at(c); }
}

#[cfg(test)]
mod tests {
    #[test]
    fn history_keeps_newest_first_without_repeats() {
        let mut v = vec![];
        for s in ["a", "b", "a", " ", "c"] {
            super::push(&mut v, super::Entry::Text(s.to_string()));
        }
        assert!(v == [super::Entry::Text("c".into()), super::Entry::Text("a".into()), super::Entry::Text("b".into())]);
        for i in 0..40 {
            super::push(&mut v, super::Entry::Text(i.to_string()));
        }
        assert!(v.len() == 25 && v[0] == super::Entry::Text("39".into()));
        assert_eq!(super::label("x\n  y\tz"), "x y z");
        assert!(super::label(&"й".repeat(100)).ends_with('…'));
        // DROPFILES (20 bytes, wide) + "C:\a\b.gif\0\0"
        let mut d = vec![20u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
        d.extend("C:\\a\\b.gif\0\0".encode_utf16().flat_map(|c| c.to_le_bytes()));
        assert_eq!(super::drop_names(&d), ["b.gif"]);
        assert_eq!(super::drop_names(&super::drop_of(std::path::Path::new(r"C:\t\x y.gif"))), ["x y.gif"]);
        let html = br#"<!--StartFragment--><img src="https://e.org/a/Rot_%28l%29.GIF?x=1&amp;y=2" alt="g"/>"#;
        assert_eq!(super::gif_url(html).as_deref(), Some("https://e.org/a/Rot_%28l%29.GIF?x=1&y=2"));
        assert_eq!(super::gif_url(br#"<img src="https://e.org/a.png">"#), None);
        assert_eq!(super::gif_url(br#"<img src="http://e.org/a.gif">"#), None);
        assert_eq!(super::gif_name("https://e.org/a/Rot_%28l%29.GIF?x=1"), "Rot_28l29.GIF");
    }
}
