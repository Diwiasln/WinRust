//! The Home page: a pseudo folder whose rows are headings and shortcuts, no files of its own: Quick access (the user's
//! folders and pins), Drives, and the files opened lately (Windows' Recent list). Rows carry absolute paths, like search results.
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use winrust_common::t;

/// The "path" of the Home page.
pub const HOME: &str = "::winrust-home";

pub fn is_home(p: &Path) -> bool {
    p.as_os_str() == HOME
}

pub fn title() -> &'static str {
    t!("Главная", "Home", ja: "ホーム", pt: "Início", zh: "主页", tr: "Ana sayfa")
}

/// (name, is folder, size, FILETIME) of every row; headings are named "?Title".
pub fn rows() -> Vec<(String, bool, u64, u64, bool)> {
    let mut v = vec![];
    let head = |v: &mut Vec<_>, s: &str| v.push((format!("?{s}"), false, 0, 0, true));
    let add = |v: &mut Vec<_>, p: &Path| {
        let m = fs::metadata(p).ok();
        v.push((p.to_string_lossy().into_owned(), m.as_ref().is_some_and(|m| m.is_dir()), m.as_ref().map_or(0, |m| m.len()), m.as_ref().map_or(0, |m| m.last_write_time()), false));
    };
    head(&mut v, t!("Быстрый доступ", "Quick access", ja: "クイック アクセス", pt: "Acesso rápido", zh: "快速访问", tr: "Hızlı erişim"));
    let mut seen = vec![];
    let mut quick: Vec<PathBuf> = std::env::var_os("USERPROFILE").map(PathBuf::from).into_iter().collect();
    quick.extend(known_folders());
    quick.extend(crate::ui::pins());
    for p in quick {
        if p.is_dir() && !seen.contains(&p) {
            add(&mut v, &p);
            seen.push(p);
        }
    }
    head(&mut v, t!("Устройства и диски", "Devices and drives", ja: "デバイスとドライブ", pt: "Dispositivos e unidades", zh: "设备和驱动器", tr: "Aygıtlar ve sürücüler"));
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
        // fixed and removable disks only: a dead network share would stall the page
        if matches!(unsafe { GetDriveTypeW(w.as_ptr()) }, 2 | 3) {
            v.push((root, true, 0, 0, false));
        }
    }
    let recent = recent_files(20);
    if !recent.is_empty() {
        head(&mut v, t!("Недавние файлы", "Recent files", ja: "最近使ったファイル", pt: "Arquivos recentes", zh: "最近的文件", tr: "Son dosyalar"));
        for p in recent {
            add(&mut v, &p);
        }
    }
    v
}

fn known_folders() -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos};
    [&FOLDERID_Desktop, &FOLDERID_Downloads, &FOLDERID_Documents, &FOLDERID_Pictures, &FOLDERID_Music, &FOLDERID_Videos].into_iter().filter_map(|id| crate::sh::known_dir(id)).collect()
}

/// The newest files of Windows' Recent folder (its shortcuts, resolved), those that still exist.
fn recent_files(max: usize) -> Vec<PathBuf> {
    let Some(dir) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Recent")) else { return vec![] };
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    let mut links: Vec<(u64, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.last_write_time(), e.path())))
        .collect();
    links.sort_by_key(|l| std::cmp::Reverse(l.0));
    let mut out: Vec<PathBuf> = vec![];
    for (_, l) in links.into_iter().take(max * 3) {
        if let Some(t) = lnk_target(&l).filter(|t| t.is_file() && !out.contains(t)) {
            out.push(t);
            if out.len() == max {
                break;
            }
        }
    }
    out
}

fn lnk_target(lnk: &Path) -> Option<PathBuf> {
    use windows::{
        Win32::{
            Foundation::MAX_PATH,
            Storage::FileSystem::WIN32_FIND_DATAW,
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ},
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{Interface, PCWSTR},
    };
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let w: Vec<u16> = lnk.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
        link.cast::<IPersistFile>().ok()?.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; MAX_PATH as usize];
        let mut fd = WIN32_FIND_DATAW::default();
        link.GetPath(&mut buf, &mut fd, 0).ok()?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        (n > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    }
}

/// The newest `max` files opened lately, with the time they were opened (FILETIME).
pub fn recent(max: usize) -> Vec<(PathBuf, u64)> {
    recent_files(max).into_iter().map(|p| { let t = fs::metadata(&p).map_or(0, |m| m.last_write_time()); (p, t) }).collect()
}
