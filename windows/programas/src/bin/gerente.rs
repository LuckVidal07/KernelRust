//! Gerenciador de arquivos do Fusao. É uma ferramenta do sistema: vê o disco inteiro, e o que
//! abre roda na sandbox de cada programa, como se viesse do menu.
#![no_std]
#![no_main]

extern crate alloc;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;
use core::cmp::Ordering;
use core::ffi::c_void;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, w};

/// A crate `windows` a espera da biblioteca C, que estes programas não usam.
#[unsafe(no_mangle)]
unsafe extern "C" fn wcslen(p: *const u16) -> usize {
    // SAFETY: contrato de `wcslen`.
    (0..).take_while(|&i| unsafe { p.add(i).read() } != 0).count()
}

const PLACES: [(&str, &str); 4] = [
    ("Documentos", "C:\\documentos"),
    ("Programas", "C:\\programas"),
    ("Dados dos programas", "C:\\sandbox"),
    ("Disco inteiro", "C:\\"),
];
const SIDE: i32 = 170;
const TOP: i32 = 38;
const BOTTOM: i32 = 24;
const SS_CENTERIMAGE: u32 = 0x200;

// Comandos do menu, dos botões e do teclado.
const OPEN: u16 = 1;
const NEW_FOLDER: u16 = 2;
const NEW_TEXT: u16 = 3;
const RENAME: u16 = 4;
const DELETE: u16 = 5;
const QUIT: u16 = 6;
const CUT: u16 = 7;
const COPY: u16 = 8;
const PASTE: u16 = 9;
const ALL: u16 = 10;
const BACK: u16 = 11;
const UP: u16 = 12;
const REFRESH: u16 = 13;
const GO: u16 = 14;
const PLACE: u16 = 20;
const LIST: u16 = 50;
const SIDEBAR: u16 = 51;

/// Uma operação demorada acabou: o resultado vem em `LPARAM`.
const DONE: u32 = WM_APP;

struct Item {
    name: String,
    folder: bool,
    size: u64,
    modified: FILETIME,
}

struct App {
    window: HWND,
    list: HWND,
    side: HWND,
    address: HWND,
    status: HWND,
    buttons: [HWND; 2],
    font: HFONT,
    path: String,
    before: Vec<String>,
    items: Vec<Item>,
    /// Caminhos copiados ou recortados, e se são para mover.
    held: Option<(Vec<String>, bool)>,
    busy: bool,
}

struct Shared(RefCell<Option<App>>);
// SAFETY: só a thread das janelas usa o conteúdo; a de cópia recebe a sua parte por valor.
unsafe impl Sync for Shared {}
static APP: Shared = Shared(RefCell::new(None));

/// Usa o estado. `f` não pode chamar nada que volte a `window`, como enviar mensagens.
fn app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.0.try_borrow_mut().ok()?.as_mut().map(f)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn narrow(s: &[u16]) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}
fn join(folder: &str, name: &str) -> String {
    format!("{}\\{name}", folder.trim_end_matches('\\'))
}
fn parent(path: &str) -> Option<String> {
    let (up, name) = path.trim_end_matches('\\').rsplit_once('\\')?;
    (!name.is_empty()).then(|| if up.ends_with(':') { format!("{up}\\") } else { up.into() })
}
fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches('\\').to_lowercase() == b.trim_end_matches('\\').to_lowercase()
}

fn why(e: &windows::core::Error) -> String {
    let text = match WIN32_ERROR::from_error(e) {
        Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => "não existe mais",
        Some(ERROR_ACCESS_DENIED) => "é do sistema, e não pode ser mudado",
        Some(ERROR_SHARING_VIOLATION | ERROR_BUSY) => "está em uso por um programa",
        Some(ERROR_ALREADY_EXISTS | ERROR_FILE_EXISTS) => "já existe",
        Some(ERROR_DISK_FULL | ERROR_HANDLE_DISK_FULL) => "o disco está cheio",
        Some(ERROR_INVALID_NAME) => "esse nome não é permitido",
        Some(ERROR_FILE_TOO_LARGE) => "o arquivo é grande demais",
        _ => return format!("erro {:#x}", e.code().0),
    };
    text.into()
}

fn say(text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let owner = app(|a| a.window).unwrap_or_default();
    let text = wide(text);
    // SAFETY: textos locais.
    unsafe { MessageBoxW(Some(owner), PCWSTR(text.as_ptr()), w!("Arquivos"), kind) }
}

// ---- disco ----

fn read(folder: &str) -> windows::core::Result<Vec<Item>> {
    let pattern = wide(&join(folder, "*"));
    let mut data = WIN32_FIND_DATAW::default();
    let mut out = Vec::new();
    // SAFETY: estruturas locais; a busca é fechada no fim.
    unsafe {
        let search = match FindFirstFileW(PCWSTR(pattern.as_ptr()), &mut data) {
            // A raiz não tem "." nem "..": vazia, não há nada para achar.
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Ok(out),
            r => r?,
        };
        loop {
            let name = narrow(&data.cFileName);
            if name != "." && name != ".." {
                out.push(Item {
                    name,
                    folder: data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
                    size: u64::from(data.nFileSizeHigh) << 32 | u64::from(data.nFileSizeLow),
                    modified: data.ftLastWriteTime,
                });
            }
            if FindNextFileW(search, &mut data).is_err() {
                break;
            }
        }
        let _ = FindClose(search);
    }
    let order = |a: &Item, b: &Item| match b.folder.cmp(&a.folder) {
        Ordering::Equal => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        o => o,
    };
    out.sort_by(order);
    Ok(out)
}

fn exists(path: &str) -> bool {
    // SAFETY: texto local.
    unsafe { GetFileAttributesW(PCWSTR(wide(path).as_ptr())) != INVALID_FILE_ATTRIBUTES }
}
fn is_folder(path: &str) -> bool {
    // SAFETY: idem.
    let a = unsafe { GetFileAttributesW(PCWSTR(wide(path).as_ptr())) };
    a != INVALID_FILE_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY.0 != 0
}

/// Um caminho livre em `folder` para algo chamado `name`: nada é substituído.
fn free(folder: &str, name: &str) -> String {
    let (stem, end) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let first = join(folder, name);
    if !exists(&first) {
        return first;
    }
    (2..).map(|n| join(folder, &format!("{stem} ({n}){end}"))).find(|p| !exists(p)).unwrap_or(first)
}

fn copy(from: &str, to: &str) -> windows::core::Result<()> {
    let (f, t) = (wide(from), wide(to));
    // SAFETY: textos locais.
    unsafe {
        if !is_folder(from) {
            return CopyFileW(PCWSTR(f.as_ptr()), PCWSTR(t.as_ptr()), true);
        }
        CreateDirectoryW(PCWSTR(t.as_ptr()), None)?;
    }
    read(from)?.iter().try_for_each(|i| copy(&join(from, &i.name), &join(to, &i.name)))
}

fn delete(path: &str) -> windows::core::Result<()> {
    let p = wide(path);
    if !is_folder(path) {
        // SAFETY: texto local.
        return unsafe { DeleteFileW(PCWSTR(p.as_ptr())) };
    }
    read(path)?.iter().try_for_each(|i| delete(&join(path, &i.name)))?;
    // SAFETY: idem.
    unsafe { RemoveDirectoryW(PCWSTR(p.as_ptr())) }
}

fn rename(from: &str, to: &str) -> windows::core::Result<()> {
    let (f, t) = (wide(from), wide(to));
    // SAFETY: textos locais. Sem opções, não substitui um que já exista.
    unsafe { MoveFileExW(PCWSTR(f.as_ptr()), PCWSTR(t.as_ptr()), MOVE_FILE_FLAGS(0)) }
}

// ---- operações demoradas, em outra thread ----

enum Work {
    Copy,
    Move,
    Delete,
}
struct Job {
    /// Janela que recebe o resultado, como número para passar de uma thread a outra.
    window: isize,
    work: Work,
    paths: Vec<String>,
    folder: String,
}

fn run(work: Work, paths: Vec<String>, folder: String) {
    let Some(window) = app(|a| (!core::mem::replace(&mut a.busy, true)).then_some(a.window)).flatten() else {
        say("Espere a operação anterior terminar.", MB_ICONINFORMATION);
        return;
    };
    status(match work {
        Work::Copy => "Copiando...",
        Work::Move => "Movendo...",
        Work::Delete => "Apagando...",
    });
    let job = Box::into_raw(Box::new(Job { window: window.0 as isize, work, paths, folder }));
    // SAFETY: a thread nova passa a ser dona de `job`.
    unsafe {
        match CreateThread(None, 0, Some(worker), Some(job.cast()), THREAD_CREATION_FLAGS(0), None) {
            Ok(h) => _ = CloseHandle(h),
            Err(_) => _ = worker(job.cast()),
        }
    }
}

extern "system" fn worker(job: *mut c_void) -> u32 {
    // SAFETY: criado por `run` só para esta chamada.
    let job = unsafe { Box::from_raw(job.cast::<Job>()) };
    let mut failed = String::new();
    for path in &job.paths {
        let name = path.rsplit('\\').next().unwrap_or(path);
        // Uma pasta dentro dela mesma não teria fim.
        let within = format!("{}\\", job.folder.trim_end_matches('\\').to_lowercase());
        let inside = within.starts_with(&format!("{}\\", path.to_lowercase()));
        let result = match job.work {
            Work::Copy | Work::Move if inside => {
                failed = format!("Não dá para pôr {name} dentro da própria pasta.");
                break;
            }
            Work::Copy => copy(path, &free(&job.folder, name)),
            Work::Move if parent(path).is_some_and(|p| same(&p, &job.folder)) => Ok(()),
            Work::Move => rename(path, &free(&job.folder, name)),
            Work::Delete => delete(path),
        };
        if let Err(e) = result {
            failed = format!("{name}: {}.", why(&e));
            break;
        }
    }
    let text = Box::into_raw(Box::new(failed));
    // SAFETY: a janela retoma `text`; se ela já não existe, ele volta para cá.
    unsafe {
        let window = HWND(job.window as *mut c_void);
        if PostMessageW(Some(window), DONE, WPARAM(0), LPARAM(text as isize)).is_err() {
            drop(Box::from_raw(text));
        }
    }
    0
}

// ---- lista ----

fn send(h: HWND, m: u32, w: usize, l: isize) -> isize {
    // SAFETY: quem chama passa o que a mensagem pede.
    unsafe { SendMessageW(h, m, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}

fn set_text(h: HWND, s: &str) {
    // SAFETY: texto local, copiado pela janela.
    let _ = unsafe { SetWindowTextW(h, PCWSTR(wide(s).as_ptr())) };
}

fn status(s: &str) {
    if let Some(h) = app(|a| a.status) {
        set_text(h, s);
    }
}

fn size(n: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let (mut tenths, mut unit) = (n * 10 / 1024, 0);
    while tenths >= 10240 && unit + 1 < UNITS.len() {
        (tenths, unit) = (tenths / 1024, unit + 1);
    }
    if tenths < 100 {
        format!("{},{} {}", tenths / 10, tenths % 10, UNITS[unit])
    } else {
        format!("{} {}", tenths / 10, UNITS[unit])
    }
}

fn date(t: &FILETIME) -> String {
    let (mut local, mut s) = (FILETIME::default(), SYSTEMTIME::default());
    // SAFETY: variáveis locais.
    let ok = unsafe {
        FileTimeToLocalFileTime(t, &mut local).is_ok()
            && windows::Win32::System::Time::FileTimeToSystemTime(&local, &mut s).is_ok()
    };
    if !ok || s.wYear < 1981 {
        return String::new();
    }
    format!("{:02}/{:02}/{} {:02}:{:02}", s.wDay, s.wMonth, s.wYear, s.wHour, s.wMinute)
}

/// Descrição e figura.
fn kind(i: &Item) -> (String, i32) {
    if i.folder {
        return ("Pasta".into(), 0);
    }
    let end = i.name.rsplit_once('.').map_or("", |p| p.1).to_lowercase();
    match end.as_str() {
        "exe" | "bat" | "cmd" => ("Programa".into(), 2),
        "txt" | "md" | "log" | "ini" => ("Texto".into(), 1),
        "" => ("Arquivo".into(), 1),
        _ => (format!("Arquivo {}", end.to_uppercase()), 1),
    }
}

fn set_cell(list: HWND, row: i32, column: i32, s: &str) {
    let mut text = wide(s);
    let item = LVITEMW { iSubItem: column, pszText: PWSTR(text.as_mut_ptr()), ..Default::default() };
    send(list, LVM_SETITEMTEXTW, row as usize, &raw const item as isize);
}

/// Mostra uma pasta. `select` é o nome do item a deixar escolhido.
fn show(path: &str, select: Option<&str>) -> bool {
    let items = match read(path) {
        Ok(items) => items,
        Err(e) => {
            say(&format!("{path}: {}.", why(&e)), MB_ICONWARNING);
            return false;
        }
    };
    let Some((window, list, address)) = app(|a| (a.window, a.list, a.address)) else { return false };
    send(list, WM_SETREDRAW, 0, 0);
    send(list, LVM_DELETEALLITEMS, 0, 0);
    for (row, i) in items.iter().enumerate() {
        let (kind, image) = kind(i);
        let chosen = select.map_or(row == 0, |s| s.eq_ignore_ascii_case(&i.name));
        let mut name = wide(&i.name);
        let state = if chosen {
            LIST_VIEW_ITEM_STATE_FLAGS(LVIS_FOCUSED.0 | LVIS_SELECTED.0)
        } else {
            LIST_VIEW_ITEM_STATE_FLAGS(0)
        };
        let item = LVITEMW {
            mask: LVIF_TEXT | LVIF_IMAGE | LVIF_STATE,
            iItem: row as i32,
            pszText: PWSTR(name.as_mut_ptr()),
            iImage: image,
            state,
            stateMask: state,
            ..Default::default()
        };
        send(list, LVM_INSERTITEMW, 0, &raw const item as isize);
        if !i.folder {
            set_cell(list, row as i32, 1, &size(i.size));
        }
        set_cell(list, row as i32, 2, &kind);
        set_cell(list, row as i32, 3, &date(&i.modified));
        if chosen {
            send(list, LVM_ENSUREVISIBLE, row, 0);
        }
    }
    send(list, WM_SETREDRAW, 1, 0);
    // SAFETY: a janela existe.
    let _ = unsafe { InvalidateRect(Some(list), None, true) };
    app(|a| {
        a.path = path.into();
        a.items = items;
    });
    set_text(address, path);
    let name = path.trim_end_matches('\\').rsplit('\\').next().unwrap_or(path);
    set_text(window, &format!("{} - Arquivos", if name.ends_with(':') { "Disco" } else { name }));
    count();
    true
}

/// Quantos itens há e quanto sobra no disco.
fn count() {
    let Some((list, total, busy)) = app(|a| (a.list, a.items.len(), a.busy)) else { return };
    if busy {
        return;
    }
    let chosen = send(list, LVM_GETSELECTEDCOUNT, 0, 0);
    let mut free = 0;
    // SAFETY: variável local.
    let _ = unsafe { GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), None, None) };
    let items = if total == 1 { "1 item".into() } else { format!("{total} itens") };
    let chosen = if chosen > 0 { format!(", {chosen} na seleção") } else { String::new() };
    status(&format!("  {items}{chosen}      {} livres no disco", size(free)));
}

fn go(path: &str) {
    let now = app(|a| a.path.clone()).unwrap_or_default();
    if show(path, None) && !same(&now, path) {
        app(|a| a.before.push(now));
    }
    focus_list();
}
fn focus_list() {
    if let Some(list) = app(|a| a.list) {
        // SAFETY: a janela existe.
        let _ = unsafe { SetFocus(Some(list)) };
    }
}

/// Posições escolhidas na lista.
fn chosen() -> Vec<usize> {
    let Some(list) = app(|a| a.list) else { return Vec::new() };
    let next = |from: isize| {
        let i = send(list, LVM_GETNEXTITEM, from as usize, LVNI_SELECTED as isize);
        (i >= 0).then_some(i)
    };
    core::iter::successors(next(-1), |&i| next(i)).map(|i| i as usize).collect()
}
fn chosen_paths() -> Vec<String> {
    let rows = chosen();
    app(|a| rows.iter().filter_map(|&i| Some(join(&a.path, &a.items.get(i)?.name))).collect()).unwrap_or_default()
}

/// Abre um arquivo ou programa, na pasta dele.
fn launch(path: &str) {
    let (file, folder) = (wide(path), wide(&parent(path).unwrap_or_default()));
    // SAFETY: textos locais.
    let r =
        unsafe { ShellExecuteW(None, w!("open"), PCWSTR(file.as_ptr()), None, PCWSTR(folder.as_ptr()), SW_SHOWNORMAL) };
    if r.0 as usize <= 32 {
        say(&format!("Não foi possível abrir {path}."), MB_ICONWARNING);
    }
}

fn open() {
    let paths = chosen_paths();
    match &paths[..] {
        [one] if is_folder(one) => go(one),
        all => all.iter().filter(|p| !is_folder(p)).for_each(|p| launch(p)),
    }
}

fn create(folder: bool) {
    let path = app(|a| a.path.clone()).unwrap_or_default();
    let new = free(&path, if folder { "Nova pasta" } else { "Novo texto.txt" });
    let name = wide(&new);
    // SAFETY: texto local; o arquivo é fechado logo.
    let result = unsafe {
        if folder {
            CreateDirectoryW(PCWSTR(name.as_ptr()), None)
        } else {
            let normal = FILE_ATTRIBUTE_NORMAL;
            CreateFileW(PCWSTR(name.as_ptr()), GENERIC_WRITE.0, FILE_SHARE_NONE, None, CREATE_NEW, normal, None)
                .and_then(|h| CloseHandle(h))
        }
    };
    match result {
        Ok(()) => {
            show(&path, new.rsplit('\\').next());
            edit_name();
        }
        Err(e) => _ = say(&format!("Não foi possível criar: {}.", why(&e)), MB_ICONWARNING),
    }
}

fn edit_name() {
    if let (Some(list), Some(&row)) = (app(|a| a.list), chosen().first()) {
        focus_list();
        send(list, LVM_EDITLABELW, row, 0);
    }
}

/// O nome digitado sobre um item. `false` mantém o antigo.
fn renamed(row: usize, name: &str) {
    let name = name.trim();
    let Some((path, old)) = app(|a| Some((a.path.clone(), a.items.get(row)?.name.clone()))).flatten() else { return };
    if name.is_empty() || name == old {
        return;
    }
    if name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        say("O nome não pode ter \\ / : * ? \" < > |", MB_ICONWARNING);
    } else if let Err(e) = rename(&join(&path, &old), &join(&path, name)) {
        say(&format!("{old}: {}.", why(&e)), MB_ICONWARNING);
    } else {
        show(&path, Some(name));
    }
}

fn command(id: u16) {
    let path = app(|a| a.path.clone()).unwrap_or_default();
    match id {
        OPEN => open(),
        NEW_FOLDER => create(true),
        NEW_TEXT => create(false),
        RENAME => edit_name(),
        DELETE => {
            let paths = chosen_paths();
            let what = match &paths[..] {
                [] => return,
                [one] => one.rsplit('\\').next().unwrap_or(one).to_string(),
                all => format!("{} itens", all.len()),
            };
            let ask = format!("Apagar {what}? Não há lixeira: não dá para desfazer.");
            if say(&ask, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES {
                run(Work::Delete, paths, path);
            }
        }
        QUIT => {
            if let Some(h) = app(|a| a.window) {
                // SAFETY: a janela é desta thread.
                let _ = unsafe { DestroyWindow(h) };
            }
        }
        CUT | COPY => {
            let paths = chosen_paths();
            if !paths.is_empty() {
                let verb = if id == CUT { "mover" } else { "copiar" };
                status(&format!("  Vá até a pasta de destino e use Colar para {verb}."));
                app(|a| a.held = Some((paths, id == CUT)));
            }
        }
        PASTE => {
            if let Some((paths, moving)) = app(|a| a.held.clone()).flatten() {
                if moving {
                    app(|a| a.held = None);
                }
                run(if moving { Work::Move } else { Work::Copy }, paths, path);
            }
        }
        ALL => {
            if let Some(list) = app(|a| a.list) {
                let item = LVITEMW { state: LVIS_SELECTED, stateMask: LVIS_SELECTED, ..Default::default() };
                send(list, LVM_SETITEMSTATE, usize::MAX, &raw const item as isize);
            }
        }
        BACK => {
            if let Some(last) = app(|a| a.before.pop()).flatten() {
                show(&last, None);
                focus_list();
            }
        }
        UP => {
            if let Some(up) = parent(&path) {
                go(&up);
            }
        }
        REFRESH => _ = show(&path, None),
        GO => {
            let Some(address) = app(|a| a.address) else { return };
            let mut buf = [0u16; 512];
            // SAFETY: área local.
            unsafe { GetWindowTextW(address, &mut buf) };
            let typed = narrow(&buf).trim().replace('/', "\\");
            let typed = if typed.starts_with('\\') { format!("C:{typed}") } else { typed };
            if exists(&typed) && !is_folder(&typed) { launch(&typed) } else { go(&typed) }
        }
        n if (PLACE..PLACE + PLACES.len() as u16).contains(&n) => {
            let place = PLACES[usize::from(n - PLACE)].1;
            if !exists(place) {
                // SAFETY: texto local. Se falhar, `go` diz por quê.
                let _ = unsafe { CreateDirectoryW(PCWSTR(wide(place).as_ptr()), None) };
            }
            go(place);
        }
        _ => {}
    }
}

// ---- janela ----

const MENUS: [(&str, &[(u16, &str)]); 3] = [
    (
        "&Arquivo",
        &[
            (OPEN, "&Abrir\tEnter"),
            (0, ""),
            (NEW_FOLDER, "&Nova pasta\tCtrl+Shift+N"),
            (NEW_TEXT, "Novo &texto\tCtrl+N"),
            (0, ""),
            (RENAME, "&Renomear\tF2"),
            (DELETE, "A&pagar\tDel"),
            (0, ""),
            (QUIT, "&Sair\tAlt+F4"),
        ],
    ),
    (
        "&Editar",
        &[
            (CUT, "Recor&tar\tCtrl+X"),
            (COPY, "&Copiar\tCtrl+C"),
            (PASTE, "C&olar\tCtrl+V"),
            (0, ""),
            (ALL, "&Selecionar tudo\tCtrl+A"),
        ],
    ),
    ("&Ir", &[(BACK, "&Voltar\tAlt+Esquerda"), (UP, "&Pasta acima\tBackspace"), (REFRESH, "&Atualizar\tF5")]),
];

fn fill(menu: HMENU, items: &[(u16, &str)]) {
    for (id, text) in items {
        let flags = if *id == 0 { MF_SEPARATOR } else { MF_STRING };
        // SAFETY: texto local, copiado pelo menu.
        let _ = unsafe { AppendMenuW(menu, flags, usize::from(*id), PCWSTR(wide(text).as_ptr())) };
    }
}

/// Menu do botão direito.
fn context(x: i32, y: i32) {
    let Some(window) = app(|a| a.window) else { return };
    let some = !chosen().is_empty();
    let items: &[(u16, &str)] = if some {
        &[
            (OPEN, "&Abrir"),
            (0, ""),
            (CUT, "Recor&tar"),
            (COPY, "&Copiar"),
            (0, ""),
            (RENAME, "&Renomear"),
            (DELETE, "A&pagar"),
        ]
    } else {
        &[
            (PASTE, "C&olar"),
            (0, ""),
            (NEW_FOLDER, "&Nova pasta"),
            (NEW_TEXT, "Novo &texto"),
            (0, ""),
            (REFRESH, "A&tualizar"),
        ]
    };
    // SAFETY: o menu é desfeito ao sair.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        fill(menu, items);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, x, y, None, window, None);
        let _ = DestroyMenu(menu);
    }
}

/// Figuras de pasta, arquivo e programa, desenhadas aqui.
fn images() -> HIMAGELIST {
    const CLEAR: COLORREF = COLORREF(0xff_00_ff);
    // SAFETY: objetos criados e desfeitos aqui, menos a lista.
    unsafe {
        let list = ImageList_Create(16, 16, ILC_COLOR32 | ILC_MASK, 3, 0);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let paint = |color: u32, [l, t, r, b]: [i32; 4]| {
            let brush = CreateSolidBrush(COLORREF(color));
            FillRect(dc, &RECT { left: l, top: t, right: r, bottom: b }, brush);
            let _ = DeleteObject(brush.into());
        };
        let pictures: [&[(u32, [i32; 4])]; 3] = [
            &[(0x2a_9a_d8, [1, 3, 7, 6]), (0x2a_9a_d8, [1, 5, 15, 14]), (0x6c_cb_ff, [2, 7, 14, 13])],
            &[
                (0x80_80_80, [3, 1, 13, 15]),
                (0xff_ff_ff, [4, 2, 12, 14]),
                (0xb0_90_70, [5, 4, 11, 5]),
                (0xb0_90_70, [5, 7, 11, 8]),
                (0xb0_90_70, [5, 10, 9, 11]),
            ],
            &[(0x90_50_20, [1, 2, 15, 14]), (0xff_ff_ff, [2, 5, 14, 13]), (0x38_8c_f2, [4, 7, 9, 11])],
        ];
        for picture in pictures {
            let bitmap = CreateCompatibleBitmap(screen, 16, 16);
            let old = SelectObject(dc, bitmap.into());
            paint(CLEAR.0, [0, 0, 16, 16]);
            picture.iter().for_each(|(color, r)| paint(*color, *r));
            SelectObject(dc, old);
            ImageList_AddMasked(list, bitmap, CLEAR);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        list
    }
}

fn child(parent: HWND, class: PCWSTR, title: &str, style: u32, id: u16, font: HFONT) -> HWND {
    let ex = if class == w!("Button") || class == w!("Static") { WINDOW_EX_STYLE(0) } else { WS_EX_CLIENTEDGE };
    let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style);
    let title = wide(title);
    let id = HMENU(usize::from(id) as *mut c_void);
    // SAFETY: textos locais, copiados pela janela.
    let h = unsafe {
        CreateWindowExW(ex, class, PCWSTR(title.as_ptr()), style, 0, 0, 0, 0, Some(parent), Some(id), None, None)
    };
    let h = h.unwrap_or_default();
    send(h, WM_SETFONT, font.0 as usize, 0);
    h
}

fn build(window: HWND) {
    // SAFETY: chamadas comuns da API.
    unsafe {
        let bar = CreateMenu().unwrap_or_default();
        for (title, items) in MENUS {
            let menu = CreatePopupMenu().unwrap_or_default();
            fill(menu, items);
            let _ = AppendMenuW(bar, MF_POPUP, menu.0 as usize, PCWSTR(wide(title).as_ptr()));
        }
        let _ = SetMenu(window, Some(bar));
        let font = CreateFontW(
            -13,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let tab = WS_TABSTOP.0;
        let list_style = tab | LVS_REPORT | LVS_SHOWSELALWAYS | LVS_EDITLABELS | LVS_SHAREIMAGELISTS;
        let app = App {
            window,
            buttons: [
                child(window, w!("Button"), "Voltar", tab, BACK, font),
                child(window, w!("Button"), "Acima", tab, UP, font),
            ],
            address: child(window, w!("Edit"), "", tab | ES_AUTOHSCROLL as u32, GO, font),
            side: child(window, w!("ListBox"), "", tab | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32, SIDEBAR, font),
            list: child(window, w!("SysListView32"), "", list_style, LIST, font),
            status: child(window, w!("Static"), "", SS_CENTERIMAGE, 0, font),
            font,
            path: String::new(),
            before: Vec::new(),
            items: Vec::new(),
            held: None,
            busy: false,
        };
        for (name, _) in PLACES {
            send(app.side, LB_ADDSTRING, 0, wide(name).as_ptr() as isize);
        }
        send(app.side, LB_SETITEMHEIGHT, 0, 24);
        send(app.list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, LVS_EX_FULLROWSELECT as isize);
        send(app.list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, images().0);
        let columns = [
            ("Nome", 300, LVCFMT_LEFT),
            ("Tamanho", 90, LVCFMT_RIGHT),
            ("Tipo", 120, LVCFMT_LEFT),
            ("Modificado", 130, LVCFMT_LEFT),
        ];
        for (i, (name, width, format)) in columns.into_iter().enumerate() {
            let mut name = wide(name);
            let column = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH | LVCF_FMT,
                fmt: format,
                cx: width,
                pszText: PWSTR(name.as_mut_ptr()),
                ..Default::default()
            };
            send(app.list, LVM_INSERTCOLUMNW, i, &raw const column as isize);
        }
        *APP.0.borrow_mut() = Some(app);
    }
}

fn arrange(width: i32, height: i32) {
    let Some((list, side, address, status, buttons)) = app(|a| (a.list, a.side, a.address, a.status, a.buttons)) else {
        return;
    };
    let middle = (height - TOP - BOTTOM).max(0);
    let places = [
        (buttons[0], [6, 6, 76, 26]),
        (buttons[1], [86, 6, 76, 26]),
        (address, [SIDE, 7, (width - SIDE - 6).max(0), 24]),
        (side, [0, TOP, SIDE - 4, middle]),
        (list, [SIDE, TOP, (width - SIDE).max(0), middle]),
        (status, [0, height - BOTTOM, width, BOTTOM]),
    ];
    for (h, [x, y, w, tall]) in places {
        // SAFETY: a janela existe.
        let _ = unsafe { MoveWindow(h, x, y, w, tall, true) };
    }
}

/// Avisos da lista.
fn notify(l: isize) -> isize {
    // SAFETY: toda WM_NOTIFY começa por um NMHDR, e o código diz o que vem depois.
    unsafe {
        let header = *(l as *const NMHDR);
        if header.idFrom != usize::from(LIST) {
            return 0;
        }
        match header.code {
            LVN_ITEMACTIVATE => open(),
            LVN_ITEMCHANGED => count(),
            LVN_ENDLABELEDITW => {
                let item = (*(l as *const NMLVDISPINFOW)).item;
                if !item.pszText.is_null() {
                    let name = item.pszText.to_string().unwrap_or_default();
                    // A lista só pode mudar depois que a edição acabar.
                    let text = Box::into_raw(Box::new(name));
                    let window = app(|a| a.window);
                    let _ = PostMessageW(window, WM_APP + 1, WPARAM(item.iItem as usize), LPARAM(text as isize));
                }
            }
            NM_RCLICK => {
                let mut at = POINT::default();
                let _ = GetCursorPos(&mut at);
                context(at.x, at.y);
            }
            _ => {}
        }
        0
    }
}

extern "system" fn window(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_CREATE => build(h),
        WM_SIZE => arrange(lp.0 as i32 & 0xffff, (lp.0 >> 16) as i32 & 0xffff),
        WM_SETFOCUS => focus_list(),
        WM_COMMAND => {
            let (id, code) = (wp.0 as u16, (wp.0 >> 16) as u32);
            match id {
                SIDEBAR if code == LBN_SELCHANGE => {
                    let at = app(|a| a.side).map_or(-1, |s| send(s, LB_GETCURSEL, 0, 0));
                    if let Ok(at) = u16::try_from(at) {
                        command(PLACE + at);
                    }
                }
                // Só o Enter, tratado em `key`, faz a barra de endereço valer.
                SIDEBAR | GO => {}
                _ if code <= 1 => command(id),
                _ => {}
            }
        }
        WM_NOTIFY => return LRESULT(notify(lp.0)),
        DONE => {
            // SAFETY: criado por `worker` para esta mensagem.
            let failed = unsafe { Box::from_raw(lp.0 as *mut String) };
            let path = app(|a| {
                a.busy = false;
                a.path.clone()
            });
            show(&path.unwrap_or_default(), None);
            if !failed.is_empty() {
                say(&failed, MB_ICONWARNING);
            }
        }
        n if n == WM_APP + 1 => {
            // SAFETY: criado por `notify` para esta mensagem.
            let name = unsafe { Box::from_raw(lp.0 as *mut String) };
            renamed(wp.0, &name);
        }
        // SAFETY: a mensagem pede o fim da thread.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: repassa o que recebeu.
        _ => return unsafe { DefWindowProcW(h, m, wp, lp) },
    }
    LRESULT(0)
}

/// Atalhos do teclado. `true` se a tecla já foi usada.
fn key(m: &MSG) -> bool {
    let Some((list, address)) = app(|a| (a.list, a.address)) else { return false };
    // SAFETY: consulta o teclado desta thread.
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(k.0)) } < 0;
    let k = VIRTUAL_KEY(m.wParam.0 as u16);
    if m.message == WM_SYSKEYDOWN && k == VK_LEFT {
        command(BACK);
        return true;
    }
    if m.message != WM_KEYDOWN {
        return false;
    }
    if k == VK_F5 {
        command(REFRESH);
        return true;
    }
    if m.hwnd == address && k == VK_RETURN {
        command(GO);
        return true;
    }
    if m.hwnd != list {
        return false;
    }
    let id = match (k, down(VK_CONTROL), down(VK_SHIFT)) {
        (VK_N, true, true) => NEW_FOLDER,
        (VK_N, true, false) => NEW_TEXT,
        (VK_X, true, _) => CUT,
        (VK_C, true, _) => COPY,
        (VK_V, true, _) => PASTE,
        (VK_A, true, _) => ALL,
        (VK_F2, ..) => RENAME,
        (VK_DELETE, ..) => DELETE,
        (VK_BACK, ..) => UP,
        _ => return false,
    };
    command(id);
    true
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let typed = String::from_utf16_lossy(programas_windows::arguments());
    let start = Some(typed.trim().trim_matches('"')).filter(|t| !t.is_empty()).unwrap_or(PLACES[0].1);
    // SAFETY: chamadas comuns da API, com estruturas locais.
    unsafe {
        let classes = INITCOMMONCONTROLSEX { dwSize: 8, dwICC: ICC_LISTVIEW_CLASSES };
        let _ = InitCommonControlsEx(&classes);
        let class = WNDCLASSW {
            lpfnWndProc: Some(window),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(16 as *mut c_void), // COLOR_BTNFACE + 1
            lpszClassName: w!("Arquivos"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let (x, y) = (CW_USEDEFAULT, CW_USEDEFAULT);
        let made = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("Arquivos"),
            w!("Arquivos"),
            style,
            x,
            y,
            860,
            540,
            None,
            None,
            None,
            None,
        );
        let Ok(h) = made else { return 1 };
        if !show(start, None) {
            show("C:\\", None);
        }
        let _ = ShowWindow(h, SW_SHOWNORMAL);
        focus_list();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if !key(&m) {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        if let Some(font) = app(|a| a.font) {
            let _ = DeleteObject(font.into());
        }
    }
    0
}
