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

// ---------- the Settings page: how folders are listed (the same switches as the folder's menu, in one place) ----------

/// The "path" of the Settings page.
pub const SETTINGS: &str = "::winrust-settings";

pub fn is_settings(p: &Path) -> bool {
    p.as_os_str() == SETTINGS
}

/// Home and Settings are pages of their own, not folders.
pub fn is_page(p: &Path) -> bool {
    is_home(p) || is_settings(p)
}

pub fn page_title(p: &Path) -> &'static str {
    if is_settings(p) { settings_title() } else { title() }
}

pub fn settings_title() -> &'static str {
    t!("Настройки", "Settings", ja: "設定", pt: "Configurações", zh: "设置", tr: "Ayarlar")
}

pub fn listing_title() -> &'static str {
    t!("Список папок", "Folder listing", ja: "フォルダーの一覧", pt: "Lista de pastas", zh: "文件夹列表", tr: "Klasör listeleme")
}

/// One row of the page: a switch (`on` is Some) or a value that changes by a click (`value`).
pub struct Opt {
    pub id: u8,
    pub title: &'static str,
    pub sub: &'static str,
    pub on: Option<bool>,
    pub value: String,
}

fn hidden_marker() -> PathBuf {
    crate::mixed_marker().with_file_name("show-hidden")
}

fn start_c_marker() -> PathBuf {
    crate::mixed_marker().with_file_name("start-in-c")
}

/// Hidden items shown: remembered between runs (Ctrl+H and the folder's menu flip it too).
pub fn hidden_on() -> bool {
    crate::SHOW_HIDDEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_hidden(on: bool) {
    crate::SHOW_HIDDEN.store(on, std::sync::atomic::Ordering::Relaxed);
    if on != hidden_marker().exists() {
        crate::flip_marker(&hidden_marker());
    }
}

/// At start: the choices made earlier.
pub fn load_saved() {
    crate::SHOW_HIDDEN.store(hidden_marker().exists(), std::sync::atomic::Ordering::Relaxed);
}

/// Where a start without a folder lands.
pub fn start_page() -> PathBuf {
    if start_c_marker().exists() { PathBuf::from(r"C:\") } else { PathBuf::from(HOME) }
}

fn sort_name(c: usize) -> &'static str {
    [
        t!("По имени", "Name", ja: "名前", pt: "Nome", zh: "名称", tr: "Ad"),
        t!("По дате изменения", "Date modified", ja: "更新日時", pt: "Data de modificação", zh: "修改日期", tr: "Değiştirme tarihi"),
        t!("По типу", "Type", ja: "種類", pt: "Tipo", zh: "类型", tr: "Tür"),
        t!("По размеру", "Size", ja: "サイズ", pt: "Tamanho", zh: "大小", tr: "Boyut"),
    ][c.min(3)]
}

pub fn options() -> Vec<Opt> {
    use std::sync::atomic::Ordering::Relaxed;
    let (col, asc) = (crate::SORT_COL.load(Relaxed), crate::SORT_ASC.load(Relaxed));
    let sw = |id, title, sub, on| Opt { id, title, sub, on: Some(on), value: String::new() };
    vec![
        sw(1, t!("Скрытые элементы", "Hidden items", ja: "隠しファイル", pt: "Itens ocultos", zh: "隐藏的项目", tr: "Gizli öğeler"),
            t!("Показывать скрытые файлы и папки (Ctrl+H)", "Show hidden files and folders (Ctrl+H)", ja: "隠しファイルとフォルダーを表示 (Ctrl+H)", pt: "Mostrar arquivos e pastas ocultos (Ctrl+H)", zh: "显示隐藏的文件和文件夹 (Ctrl+H)", tr: "Gizli dosya ve klasörleri göster (Ctrl+H)"), hidden_on()),
        sw(2, t!("Папки сверху", "Folders first", ja: "フォルダーを先頭に表示", pt: "Pastas primeiro", zh: "文件夹优先", tr: "Önce klasörler"),
            t!("Папки идут перед файлами при любой сортировке", "Folders are listed before files, whatever the order", ja: "どの並べ替えでもフォルダーをファイルより前に表示", pt: "As pastas vêm antes dos arquivos em qualquer ordem", zh: "无论怎样排序，文件夹都排在文件之前", tr: "Hangi sırayla olursa olsun klasörler dosyalardan önce gelir"), !crate::mixed_marker().exists()),
        sw(3, t!("Группировать по дате", "Group by date", ja: "日付でグループ化", pt: "Agrupar por data", zh: "按日期分组", tr: "Tarihe göre grupla"),
            t!("Заголовки «Сегодня», «Вчера», «Ранее на этой неделе»…", "Headings like Today, Yesterday, Earlier this week\u{2026}", ja: "「今日」「昨日」「今週」などの見出し", pt: "Títulos como Hoje, Ontem, No início desta semana\u{2026}", zh: "显示「今天」「昨天」「本周早些时候」等标题", tr: "Bugün, Dün, Bu hafta erken\u{2026} gibi başlıklar"), crate::group_on()),
        sw(4, t!("Предпросмотр при наведении", "Preview on hover", ja: "ポイントしてプレビュー", pt: "Pré-visualizar ao passar o mouse", zh: "悬停预览", tr: "Üzerine gelince önizle"),
            t!("Показывать содержимое файла, когда на него наведён указатель", "Show a file's contents while the pointer rests on it", ja: "ポインターを置いたファイルの内容を表示", pt: "Mostrar o conteúdo do arquivo ao parar o ponteiro sobre ele", zh: "指针停在文件上时显示其内容", tr: "İmleç bir dosyanın üzerinde durunca içeriğini göster"), !crate::preview::off_marker().exists()),
        sw(5, t!("Все папки в одном окне", "All folders in one window", ja: "すべてのフォルダーを 1 つのウィンドウで", pt: "Todas as pastas em uma janela", zh: "所有文件夹使用同一窗口", tr: "Tüm klasörler tek pencerede"),
            t!("Новая папка открывается вкладкой в уже открытом окне", "A new folder opens as a tab of the window already open", ja: "新しいフォルダーは開いているウィンドウのタブで開く", pt: "Uma nova pasta abre como aba da janela já aberta", zh: "新文件夹在已打开的窗口中作为标签页打开", tr: "Yeni klasör, açık olan pencerede sekme olarak açılır"), crate::single_window()),
        sw(6, t!("Начинать с главной страницы", "Start on the Home page", ja: "ホームから開始", pt: "Começar na página inicial", zh: "从主页开始", tr: "Ana sayfa ile başla"),
            t!("Без выбранной папки открывается Главная, а не диск C:", "Without a folder, open Home instead of drive C:", ja: "フォルダーを指定しないときは C: ではなくホームを開く", pt: "Sem pasta escolhida, abre o Início em vez da unidade C:", zh: "未指定文件夹时打开主页而不是 C: 盘", tr: "Klasör verilmeyince C: yerine Ana sayfa açılır"), !start_c_marker().exists()),
        Opt { id: 7, title: t!("Сортировка", "Sort by", ja: "並べ替え", pt: "Classificar por", zh: "排序方式", tr: "Sırala"), sub: t!("Нажмите, чтобы сменить столбец", "Click to change the column", ja: "クリックで項目を切り替え", pt: "Clique para mudar a coluna", zh: "点击切换排序列", tr: "Sütunu değiştirmek için tıklayın"), on: None, value: sort_name(col).to_string() },
        Opt { id: 8, title: t!("Порядок", "Order", ja: "順序", pt: "Ordem", zh: "顺序", tr: "Sıra"), sub: t!("Нажмите, чтобы изменить направление", "Click to flip the direction", ja: "クリックで向きを切り替え", pt: "Clique para inverter a direção", zh: "点击切换方向", tr: "Yönü çevirmek için tıklayın"), on: None, value: if asc { t!("По возрастанию", "Ascending", ja: "昇順", pt: "Crescente", zh: "升序", tr: "Artan") } else { t!("По убыванию", "Descending", ja: "降順", pt: "Decrescente", zh: "降序", tr: "Azalan") }.to_string() },
    ]
}

/// A click on row `id`.
pub fn toggle(id: u8) {
    use std::sync::atomic::Ordering::Relaxed;
    match id {
        1 => set_hidden(!hidden_on()),
        2 => crate::flip_marker(&crate::mixed_marker()),
        3 => crate::flip_marker(&crate::group_marker()),
        4 => crate::flip_marker(&crate::preview::off_marker()),
        5 => crate::flip_marker(&crate::separate_marker()),
        6 => crate::flip_marker(&start_c_marker()),
        7 => crate::SORT_COL.store((crate::SORT_COL.load(Relaxed) + 1) % 4, Relaxed),
        8 => crate::SORT_ASC.store(!crate::SORT_ASC.load(Relaxed), Relaxed),
        _ => return,
    }
    if id >= 7 {
        let _ = fs::write(crate::sort_file(), format!("{} {}", crate::SORT_COL.load(Relaxed), crate::SORT_ASC.load(Relaxed) as u8));
    }
}
