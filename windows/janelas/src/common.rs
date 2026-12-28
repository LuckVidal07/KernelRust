//! Os diálogos prontos da `comdlg32.dll`: abrir e salvar arquivos, fonte, cor, localizar e
//! substituir. São nossos, e ignoram os ganchos e modelos que um programa queira somar a
//! eles. Não há impressoras: imprimir sempre avisa isso.

use crate::controls::color;
use crate::dialog::*;
use crate::menu::Drawn;
use crate::types::*;
use crate::*;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicU32, Ordering};

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn FindFirstFileW(path: *const u16, out: *mut u8) -> isize;
    fn FindNextFileW(h: isize, out: *mut u8) -> i32;
    fn FindClose(h: isize) -> i32;
    fn GetFileAttributesW(path: *const u16) -> u32;
    fn GetCurrentDirectoryW(cap: u32, out: *mut u16) -> u32;
    fn GetEnvironmentVariableW(name: *const u16, out: *mut u16, cap: u32) -> u32;
    fn SetCurrentDirectoryW(path: *const u16) -> i32;
    fn PathCombineW(out: *mut u16, folder: *const u16, name: *const u16) -> *mut u16;
    fn PathMatchSpecW(name: *const u16, spec: *const u16) -> i32;
    fn PathFindFileNameW(path: *const u16) -> *const u16;
    fn PathFindExtensionW(path: *const u16) -> *const u16;
    fn PathRemoveFileSpecW(path: *mut u16) -> i32;
    fn StrCmpLogicalW(a: *const u16, b: *const u16) -> i32;
}

const MAX_PATH: usize = 260;
const OK: usize = 1;
const CANCEL: usize = 2;
/// DWLP_USER: onde cada diálogo guarda o seu estado.
const STATE_AT: i32 = 16;

/// CommDlgExtendedError. Zero também quando a pessoa desiste.
static ERROR: AtomicU32 = AtomicU32::new(0);
const NO_PRINTER: u32 = 0x1008;
const SMALL_BUFFER: u32 = 0x3003;
#[unsafe(no_mangle)]
pub extern "system" fn CommDlgExtendedError() -> u32 {
    ERROR.load(Ordering::Relaxed)
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Um controle: classe, estilo, área em unidades de diálogo, número e texto.
type Item<'a> = (&'a str, u32, [i16; 4], u16, &'a str);
const BUTTON: u32 = ws::TABSTOP;
const DEFAULT: u32 = ws::TABSTOP | 1;
const CHECK: u32 = ws::TABSTOP | 3;
const FIELD: u32 = ws::TABSTOP | 0x80 | ws::BORDER;
const DROP_LIST: u32 = ws::TABSTOP | ws::VSCROLL | 3;
const OWNER_DRAWN: u32 = 0xb;

/// Monta um DLGTEMPLATE.
fn template(title: &str, w: i16, h: i16, items: &[Item]) -> Vec<u32> {
    // DS_MODALFRAME, DS_SETFONT e uma janela com título e botão de fechar.
    const STYLE: u32 = 0x80 | 0x40 | ws::POPUP | ws::CAPTION | 0x8_0000 | ws::VISIBLE;
    let mut t: Vec<u16> = Vec::new();
    let long = |t: &mut Vec<u16>, v: u32| t.extend([v as u16, (v >> 16) as u16]);
    long(&mut t, STYLE);
    long(&mut t, 0);
    t.extend([items.len() as u16, 0, 0, w as u16, h as u16, 0, 0]);
    t.extend(utf16(title));
    t.push(8);
    t.extend(utf16("MS Shell Dlg"));
    for (class, style, area, id, text) in items {
        if t.len() % 2 != 0 {
            t.push(0);
        }
        long(&mut t, style | ws::CHILD | ws::VISIBLE);
        long(&mut t, 0);
        t.extend(area.iter().map(|v| *v as u16));
        t.push(*id);
        t.extend(utf16(class));
        t.extend(utf16(text));
        t.push(0);
    }
    if t.len() % 2 != 0 {
        t.push(0);
    }
    t.chunks(2).map(|p| u32::from(p[0]) | u32::from(p[1]) << 16).collect()
}
type Proc = extern "system" fn(Hwnd, u32, usize, isize) -> isize;
/// Mostra um diálogo que usa `state` até ser fechado.
fn show<T>(owner: Hwnd, template: &[u32], proc: Proc, state: &mut T) -> isize {
    // SAFETY: o modelo e o estado vivem até o diálogo terminar.
    unsafe {
        DialogBoxIndirectParamW(
            0,
            template.as_ptr().cast(),
            owner,
            proc as *const () as usize,
            &raw mut *state as isize,
        )
    }
}
/// Ponteiro para o estado de um diálogo, nulo antes de WM_INITDIALOG.
fn own<T>(h: Hwnd, m: u32, l: isize) -> *mut T {
    if m == wm::INITDIALOG {
        window::SetWindowLongPtrW(h, STATE_AT, l);
    }
    window::GetWindowLongPtrW(h, STATE_AT) as *mut T
}
fn item_text(h: Hwnd, id: i32) -> Vec<u16> {
    let c = GetDlgItem(h, id);
    let n = window::GetWindowTextLengthW(c);
    let mut t = alloc::vec![0; n.max(0) as usize + 1];
    let n = window::GetWindowTextW(c, t.as_mut_ptr(), t.len() as i32);
    t.truncate(n.max(0) as usize);
    t
}
fn put_text(h: Hwnd, id: i32, text: &[u16]) {
    SetDlgItemTextW(h, id, ended(text).as_ptr());
}
fn tell(h: Hwnd, id: i32, m: u32, w: usize, l: isize) -> isize {
    SendDlgItemMessageW(h, id, m, w, l)
}
fn say(h: Hwnd, text: &[u16], kind: u32) -> i32 {
    let title = state().windows.get(&h).map(|w| ended(&w.title)).unwrap_or_default();
    // SAFETY: textos locais.
    unsafe { MessageBoxW(h, ended(text).as_ptr(), title.as_ptr(), kind) }
}
const WARNING: u32 = 0x30;

// ---- abrir e salvar ----

mod ofn {
    pub const OVERWRITE_PROMPT: u32 = 2;
    pub const NO_CHANGE_DIR: u32 = 8;
    pub const MULTIPLE: u32 = 0x200;
    pub const OTHER_EXTENSION: u32 = 0x400;
    pub const PATH_MUST_EXIST: u32 = 0x800;
    pub const FILE_MUST_EXIST: u32 = 0x1000;
    pub const CREATE_PROMPT: u32 = 0x2000;
}
/// OPENFILENAME, igual para as duas formas de texto.
#[repr(C)]
pub struct Chooser {
    size: u32,
    owner: Hwnd,
    instance: usize,
    filter: usize,
    custom: usize,
    custom_cap: u32,
    index: u32,
    file: usize,
    file_cap: u32,
    title_out: usize,
    title_cap: u32,
    folder: usize,
    title: usize,
    flags: u32,
    name_at: u16,
    extension_at: u16,
    extension: usize,
    data: usize,
    hook: usize,
    template: usize,
}
struct Files {
    save: bool,
    flags: u32,
    folder: Vec<u16>,
    /// Nomes e padrões do filtro.
    filters: Vec<(Vec<u16>, Vec<u16>)>,
    filter: usize,
    start: Vec<u16>,
    extension: Vec<u16>,
    entries: Vec<(Vec<u16>, bool)>,
    chosen: Vec<Vec<u16>>,
}
mod files {
    pub const LIST: i32 = 0x460;
    pub const NAME: i32 = 0x480;
    pub const FILTER: i32 = 0x470;
    pub const PATH: i32 = 0x440;
    pub const UP: i32 = 0x441;
}
const DIRECTORY: u32 = 0x10;

fn attributes(path: &[u16]) -> Option<u32> {
    // SAFETY: texto local.
    Some(unsafe { GetFileAttributesW(ended(path).as_ptr()) }).filter(|&a| a != u32::MAX)
}
fn is_folder(path: &[u16]) -> bool {
    attributes(path).is_some_and(|a| a & DIRECTORY != 0)
}
fn combine(folder: &[u16], name: &[u16]) -> Vec<u16> {
    let mut out = [0u16; MAX_PATH];
    // SAFETY: textos locais, e a área tem MAX_PATH.
    unsafe {
        PathCombineW(out.as_mut_ptr(), ended(folder).as_ptr(), ended(name).as_ptr());
        apoio::wstr(out.as_ptr()).to_vec()
    }
}
fn parent(path: &[u16]) -> Vec<u16> {
    let mut p = ended(path);
    // SAFETY: idem; o texto só encolhe.
    unsafe {
        PathRemoveFileSpecW(p.as_mut_ptr());
        apoio::wstr(p.as_ptr()).to_vec()
    }
}
/// Posição do nome e a da extensão, sem o ponto (zero se não houver).
fn parts(path: &[u16]) -> (usize, usize) {
    let p = ended(path);
    // SAFETY: idem.
    unsafe {
        let name = PathFindFileNameW(p.as_ptr()).offset_from(p.as_ptr()) as usize;
        let e = PathFindExtensionW(p.as_ptr()).offset_from(p.as_ptr()) as usize;
        (name, if e < path.len() { e + 1 } else { 0 })
    }
}

impl Files {
    fn read(&mut self) {
        let spec = self.filters.get(self.filter).map_or_else(|| utf16("*.*"), |f| ended(&f.1));
        let mut data = [0u8; 592];
        self.entries.clear();
        // SAFETY: textos locais, e WIN32_FIND_DATAW tem 592 bytes, com o nome em 44.
        unsafe {
            let all = ended(&combine(&self.folder, &utf16("*")[..1]));
            let find = FindFirstFileW(all.as_ptr(), data.as_mut_ptr());
            if find != -1 {
                loop {
                    let a = data.as_ptr().cast::<u32>().read_unaligned();
                    let name: Vec<u16> = data[44..564]
                        .chunks(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .take_while(|&c| c != 0)
                        .collect();
                    let folder = a & DIRECTORY != 0;
                    let dots = name.iter().all(|&c| c == u16::from(b'.'));
                    if !dots && (folder || PathMatchSpecW(ended(&name).as_ptr(), spec.as_ptr()) != 0) {
                        self.entries.push((name, folder));
                    }
                    if FindNextFileW(find, data.as_mut_ptr()) == 0 {
                        break;
                    }
                }
                FindClose(find);
            }
        }
        self.entries.sort_by(|a, b| {
            // SAFETY: idem.
            b.1.cmp(&a.1).then_with(|| unsafe { StrCmpLogicalW(ended(&a.0).as_ptr(), ended(&b.0).as_ptr()) }.cmp(&0))
        });
    }
    fn fill(&mut self, h: Hwnd) {
        self.read();
        put_text(h, files::PATH, &self.folder);
        tell(h, files::LIST, 0x184, 0, 0);
        for (name, _) in &self.entries {
            tell(h, files::LIST, 0x180, 0, ended(name).as_ptr() as isize);
        }
        window::EnableWindow(GetDlgItem(h, files::UP), (parent(&self.folder).len() < self.folder.len()).into());
    }
    fn enter(&mut self, h: Hwnd, folder: Vec<u16>) {
        self.folder = folder;
        self.fill(h);
        put_text(h, files::NAME, &[]);
    }
    /// Os nomes escritos: um só, ou vários entre aspas.
    fn names(&self, text: &[u16]) -> Vec<Vec<u16>> {
        const QUOTE: u16 = b'"' as u16;
        let trimmed = |t: &[u16]| {
            let a = t.iter().take_while(|&&c| c == 32).count();
            let b = t.iter().rposition(|&c| c != 32).map_or(a, |i| i + 1);
            t[a..b].to_vec()
        };
        if text.contains(&QUOTE) {
            text.split(|&c| c == QUOTE).skip(1).step_by(2).map(trimmed).filter(|t| !t.is_empty()).collect()
        } else {
            Some(trimmed(text)).filter(|t| !t.is_empty()).into_iter().collect()
        }
    }
    /// Confere o que foi escrito. Devolve se o diálogo pode terminar.
    fn accept(&mut self, h: Hwnd) -> bool {
        let names = self.names(&item_text(h, files::NAME));
        if let [name] = &names[..] {
            let path = combine(&self.folder, name);
            if is_folder(&path) {
                self.enter(h, path);
                return false;
            }
            if name.iter().any(|&c| c == u16::from(b'*') || c == u16::from(b'?')) {
                self.filters.push((name.clone(), name.clone()));
                self.filter = self.filters.len() - 1;
                self.fill(h);
                return false;
            }
        }
        let mut chosen = Vec::new();
        for name in &names {
            let mut path = combine(&self.folder, name);
            // O que falta no fim do nome vem do programa.
            if parts(&path).1 == 0 && !self.extension.is_empty() && (self.save || attributes(&path).is_none()) {
                let longer = [&path[..], &[u16::from(b'.')], &self.extension].concat();
                if self.save || attributes(&longer).is_some() {
                    path = longer;
                }
            }
            let ask = |text: &str, kind: u32| say(h, &[&path[..], &utf16(text)].concat(), kind | WARNING);
            const YES_NO: u32 = 4;
            const YES: i32 = 6;
            let there = attributes(&path).is_some();
            if self.flags & (ofn::PATH_MUST_EXIST | ofn::FILE_MUST_EXIST) != 0 && !is_folder(&parent(&path)) {
                ask("\nEsta pasta não existe.", 0);
                return false;
            }
            if !self.save && !there && self.flags & ofn::FILE_MUST_EXIST != 0 {
                ask("\nEste arquivo não existe.", 0);
                return false;
            }
            if !self.save
                && !there
                && self.flags & ofn::CREATE_PROMPT != 0
                && ask("\nEste arquivo não existe. Quer criá-lo?", YES_NO) != YES
            {
                return false;
            }
            if self.save
                && there
                && self.flags & ofn::OVERWRITE_PROMPT != 0
                && ask("\nEste arquivo já existe. Quer trocá-lo?", YES_NO) != YES
            {
                return false;
            }
            chosen.push(path);
        }
        self.chosen = chosen;
        !self.chosen.is_empty()
    }
}
extern "system" fn files_proc(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let f = own::<Files>(h, m, l);
    if f.is_null() {
        return 0;
    }
    // Cada braço cria a sua referência e a solta antes de um que possa voltar aqui: as
    // mensagens dos controles chegam enquanto a lista é preenchida.
    // SAFETY: o estado vive em `choose_files` até o diálogo terminar, nesta mesma thread.
    unsafe {
        match m {
            wm::INITDIALOG => {
                for (name, _) in &(*f).filters {
                    tell(h, files::FILTER, 0x143, 0, ended(name).as_ptr() as isize);
                }
                tell(h, files::FILTER, 0x14e, (*f).filter, 0);
                let start = core::mem::take(&mut (*f).start);
                (*f).fill(h);
                put_text(h, files::NAME, &start);
                window::SetFocus(GetDlgItem(h, files::NAME));
                tell(h, files::NAME, 0xb1, 0, -1);
                0
            }
            wm::MEASUREITEM => {
                let item = &mut *(l as *mut crate::menu::Measured);
                item.height += 2;
                1
            }
            wm::DRAWITEM => {
                draw_file(&*(l as *const Drawn), &(*f).entries);
                1
            }
            wm::COMMAND => {
                let (id, code) = ((w & 0xffff) as i32, w >> 16);
                let list = || tell(h, files::LIST, 0x188, 0, 0) as usize;
                match (id, code) {
                    (files::LIST, 1) => {
                        let mut names = Vec::new();
                        for (i, (name, folder)) in (*f).entries.iter().enumerate() {
                            if !folder && tell(h, files::LIST, 0x187, i, 0) > 0 {
                                names.push(name.clone());
                            }
                        }
                        if let [name] = &names[..] {
                            put_text(h, files::NAME, name);
                        } else if !names.is_empty() {
                            let quote = [u16::from(b'"')];
                            let all: Vec<_> = names.iter().map(|n| [&quote[..], n, &quote].concat()).collect();
                            put_text(h, files::NAME, &all.join(&32));
                        }
                    }
                    (files::LIST, 2) => match (&*f).entries.get(list()).cloned() {
                        Some((name, true)) => {
                            let to = combine(&(*f).folder, &name);
                            (*f).enter(h, to);
                        }
                        Some(_) => _ = queue::PostMessageW(h, wm::COMMAND, OK, 0),
                        None => {}
                    },
                    (files::FILTER, 1) => {
                        (*f).filter = tell(h, files::FILTER, 0x147, 0, 0).max(0) as usize;
                        (*f).fill(h);
                    }
                    (files::UP, 0) => {
                        let up = parent(&(*f).folder);
                        (*f).enter(h, up);
                    }
                    (1, _) => {
                        // Enter na lista, sobre uma pasta, entra nela.
                        let entry = (&*f).entries.get(list()).cloned();
                        match entry {
                            Some((name, true)) if window::GetFocus() == GetDlgItem(h, files::LIST) => {
                                let to = combine(&(*f).folder, &name);
                                (*f).enter(h, to);
                            }
                            _ => {
                                if (*f).accept(h) {
                                    EndDialog(h, 1);
                                }
                            }
                        }
                    }
                    (2, _) => _ = EndDialog(h, 0),
                    _ => return 0,
                }
                1
            }
            _ => 0,
        }
    }
}
/// Um item da lista: um pequeno desenho de pasta ou de folha, e o nome.
fn draw_file(item: &Drawn, entries: &[(Vec<u16>, bool)]) {
    let Some((name, folder)) = entries.get(item.item as usize) else { return };
    let r = item.area;
    let chosen = item.state & 1 != 0;
    color(item.dc, &r, if chosen { 0x00_78d7 } else { 0xff_ffff });
    let (x, y) = (r.l + 4, r.t + (r.h() - 12) / 2);
    if *folder {
        color(item.dc, &Rect::sized(x, y + 1, 6, 3), 0xd9_a520);
        color(item.dc, &Rect::sized(x, y + 3, 14, 9), 0xff_ce4a);
    } else {
        color(item.dc, &Rect::sized(x + 2, y, 10, 12), 0x90_9090);
        color(item.dc, &Rect::sized(x + 3, y + 1, 8, 10), 0xff_ffff);
        for line in [3, 5, 7] {
            color(item.dc, &Rect::sized(x + 4, y + line, 6, 1), 0xb0_b0b0);
        }
    }
    let old = gdi::SetTextColor(item.dc, if chosen { 0xff_ffff } else { 0 });
    gdi::SetBkMode(item.dc, 1);
    let mut at = Rect { l: x + 20, ..r };
    // SAFETY: variáveis locais.
    unsafe { text::DrawTextW(item.dc, name.as_ptr(), name.len() as i32, &mut at, 0x8824) };
    gdi::SetTextColor(item.dc, old);
}

/// Pares de textos, terminados por um vazio.
unsafe fn pairs(mut next: impl FnMut() -> Vec<u16>) -> Vec<(Vec<u16>, Vec<u16>)> {
    let mut out = Vec::new();
    loop {
        let name = next();
        if name.is_empty() {
            return out;
        }
        out.push((name, next()));
    }
}
/// Mostra o diálogo. Devolve os caminhos, o filtro escolhido e a pasta.
unsafe fn choose_files(c: &Chooser, save: bool, ansi: bool) -> Option<(Vec<Vec<u16>>, usize, Vec<u16>)> {
    // SAFETY: contrato das funções que chamam esta: textos terminados em zero, ou nulos.
    let text = |p: usize| unsafe { if ansi { widen(p as *const u8) } else { apoio::wstr(p as *const u16).to_vec() } };
    let mut at = c.filter;
    let filters = if at == 0 {
        Vec::new()
    } else {
        // SAFETY: idem: a lista termina em um texto vazio.
        unsafe {
            pairs(|| {
                let t = text(at);
                at += if ansi { apoio::cstr(at as *const u8).len() + 1 } else { (t.len() + 1) * 2 };
                t
            })
        }
    };
    let mut current = [0u16; MAX_PATH];
    // SAFETY: área local.
    let n = unsafe { GetCurrentDirectoryW(MAX_PATH as u32, current.as_mut_ptr()) } as usize;
    let current = &current[..n.min(MAX_PATH - 1)];
    let mut start = text(c.file);
    let mut folder = combine(current, &text(c.folder));
    // Na raiz, onde um programa começa, não se grava nada: melhor a pasta do usuário.
    if c.folder == 0 && parent(&folder).len() == folder.len() {
        let mut own = [0u16; MAX_PATH];
        // SAFETY: área local.
        let n = unsafe {
            GetEnvironmentVariableW(ended(&wide(b"USERPROFILE")).as_ptr(), own.as_mut_ptr(), MAX_PATH as u32)
        };
        if (1..MAX_PATH as u32).contains(&n) {
            folder = own[..n as usize].to_vec();
        }
    }
    if !start.is_empty() {
        let whole = combine(&folder, &start);
        let above = parent(&whole);
        if is_folder(&above) {
            start = whole[parts(&whole).0..].to_vec();
            folder = above;
        }
    }
    if !is_folder(&folder) {
        folder = current.to_vec();
    }
    let mut f = Files {
        save,
        flags: c.flags,
        folder,
        filter: (c.index.max(1) as usize - 1).min(filters.len().saturating_sub(1)),
        filters: if filters.is_empty() {
            alloc::vec![(wide("Todos os arquivos".as_bytes()), wide(b"*.*"))]
        } else {
            filters
        },
        start,
        extension: text(c.extension),
        entries: Vec::new(),
        chosen: Vec::new(),
    };
    let title = alloc::string::String::from_utf16_lossy(&text(c.title));
    let title = if !title.is_empty() {
        &title[..]
    } else if save {
        "Salvar como"
    } else {
        "Abrir"
    };
    // LBS_NOTIFY, OWNERDRAWFIXED e HASSTRINGS.
    let list = ws::TABSTOP | ws::VSCROLL | ws::BORDER | 0x51 | if c.flags & ofn::MULTIPLE != 0 { 0x800 } else { 0 };
    let t = template(
        title,
        300,
        192,
        &[
            // SS_PATHELLIPSIS, no meio da altura.
            ("Static", 0x8200, [34, 6, 260, 12], files::PATH as u16, ""),
            ("Button", BUTTON, [6, 5, 24, 13], files::UP as u16, "&^"),
            ("ListBox", list, [6, 22, 288, 124], files::LIST as u16, ""),
            ("Static", 0, [6, 153, 34, 10], u16::MAX, "&Nome:"),
            ("Edit", FIELD, [42, 151, 194, 13], files::NAME as u16, ""),
            ("Static", 0, [6, 173, 34, 10], u16::MAX, "&Tipo:"),
            ("ComboBox", DROP_LIST, [42, 171, 194, 90], files::FILTER as u16, ""),
            ("Button", DEFAULT, [242, 150, 52, 14], OK as u16, if save { "&Salvar" } else { "&Abrir" }),
            ("Button", BUTTON, [242, 170, 52, 14], CANCEL as u16, "Cancelar"),
        ],
    );
    (show(c.owner, &t, files_proc, &mut f) == 1).then(|| (f.chosen, f.filter, f.folder))
}
/// O que vai para `lpstrFile`: um caminho, ou a pasta e os nomes, separados por zeros.
fn answer(chosen: &[Vec<u16>], several: bool, folder: &[u16]) -> Vec<u16> {
    match chosen {
        [one] => one.clone(),
        _ if several => {
            let names = chosen.iter().map(|p| p[parts(p).0..].to_vec());
            let mut out = core::iter::once(folder.to_vec()).chain(names).collect::<Vec<_>>().join(&0);
            out.push(0);
            out
        }
        _ => Vec::new(),
    }
}
unsafe fn file_dialog(c: *mut Chooser, save: bool, ansi: bool) -> i32 {
    ERROR.store(0, Ordering::Relaxed);
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let c = &mut *c;
        let Some((chosen, filter, folder)) = choose_files(c, save, ansi) else { return 0 };
        let text = answer(&chosen, c.flags & ofn::MULTIPLE != 0, &folder);
        let (name, extension) = match &chosen[..] {
            [one] => parts(one),
            _ => (folder.len() + 1, 0),
        };
        // Posições na forma de texto que o programa vai ler.
        let place = |i: usize| if ansi { narrow(&text[..i.min(text.len())]).len() } else { i } as u16;
        (c.name_at, c.extension_at, c.index) = (place(name), place(extension), filter as u32 + 1);
        let same = {
            let own =
                if ansi { widen(c.extension as *const u8) } else { apoio::wstr(c.extension as *const u16).to_vec() };
            extension > 0 && same_text(&own, &text[extension..])
        };
        c.flags =
            if same || c.extension == 0 { c.flags & !ofn::OTHER_EXTENSION } else { c.flags | ofn::OTHER_EXTENSION };
        if c.flags & ofn::NO_CHANGE_DIR == 0 {
            SetCurrentDirectoryW(ended(&folder).as_ptr());
        }
        let bytes = narrow(&text);
        let size = if ansi { bytes.len() } else { text.len() } + 1;
        if c.file != 0 {
            if size > c.file_cap as usize {
                ERROR.store(SMALL_BUFFER, Ordering::Relaxed);
                if c.file_cap >= 2 {
                    (c.file as *mut u16).write_unaligned(size as u16);
                }
                return 0;
            }
            if ansi {
                copy(&bytes, c.file as *mut u8, c.file_cap as i32);
            } else {
                copy(&text, c.file as *mut u16, c.file_cap as i32);
            }
        }
        if c.title_out != 0 {
            let title = &text[name.min(text.len())..];
            if ansi {
                copy(&narrow(title), c.title_out as *mut u8, c.title_cap as i32);
            } else {
                copy(title, c.title_out as *mut u16, c.title_cap as i32);
            }
        }
        1
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetOpenFileNameW(c: *mut Chooser) -> i32 {
    // SAFETY: contrato da função.
    unsafe { file_dialog(c, false, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetOpenFileNameA(c: *mut Chooser) -> i32 {
    // SAFETY: idem.
    unsafe { file_dialog(c, false, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSaveFileNameW(c: *mut Chooser) -> i32 {
    // SAFETY: idem.
    unsafe { file_dialog(c, true, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSaveFileNameA(c: *mut Chooser) -> i32 {
    // SAFETY: idem.
    unsafe { file_dialog(c, true, true) }
}
/// Zero se deu certo, ou o espaço que falta.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileTitleW(path: *const u16, out: *mut u16, cap: u16) -> i16 {
    // SAFETY: idem.
    let p = unsafe { apoio::wstr(path) };
    let name = &p[parts(p).0..];
    if name.is_empty() {
        return -1;
    }
    if name.len() >= cap.into() {
        return name.len() as i16 + 1;
    }
    // SAFETY: idem; coube.
    unsafe { copy(name, out, cap.into()) };
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileTitleA(path: *const u8, out: *mut u8, cap: u16) -> i16 {
    // SAFETY: idem.
    let p = unsafe { widen(path) };
    let name = narrow(&p[parts(&p).0..]);
    if name.is_empty() {
        return -1;
    }
    if name.len() >= cap.into() {
        return name.len() as i16 + 1;
    }
    // SAFETY: idem.
    unsafe { copy(&name, out, cap.into()) };
    0
}

// ---- fonte ----

mod cf {
    pub const INIT: u32 = 0x40;
    pub const EFFECTS: u32 = 0x100;
    pub const FIXED_ONLY: u32 = 0x4000;
}
/// CHOOSEFONT.
#[repr(C)]
pub struct FontChooser {
    size: u32,
    owner: Hwnd,
    dc: usize,
    font: *mut u8,
    points: i32,
    flags: u32,
    color: u32,
    data: usize,
    hook: usize,
    template: usize,
    instance: usize,
    style: usize,
    kind: u16,
    _pad: u16,
    least: i32,
    most: i32,
}
struct FontState {
    names: Vec<Vec<u16>>,
    name: usize,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    points: i32,
    effects: bool,
    /// A fonte da amostra.
    sample: usize,
}
mod font {
    pub const NAME: i32 = 0x470;
    pub const STYLE: i32 = 0x471;
    pub const SIZE: i32 = 0x472;
    pub const STRIKE: i32 = 0x410;
    pub const UNDERLINE: i32 = 0x411;
    pub const SAMPLE: i32 = 0x444;
}
impl FontState {
    fn make(&self) -> usize {
        let mut s = state();
        let weight = if self.bold { 700 } else { 400 };
        let flags = [self.italic, self.underline, self.strike, false, false, false, false, false].map(u8::from);
        let name = self.names.get(self.name).cloned().unwrap_or_default();
        let f = s.new_font([-(self.points * 96 / 72), 0, 0, 0, weight], flags, name);
        s.add(gdi::Object::Font(f))
    }
    fn show(&mut self, h: Hwnd) {
        let new = self.make();
        let old = core::mem::replace(&mut self.sample, new);
        tell(h, font::SAMPLE, wm::SETFONT, self.sample, 1);
        gdi::DeleteObject(old);
    }
}
extern "system" fn font_proc(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let f = own::<FontState>(h, m, l);
    if f.is_null() {
        return 0;
    }
    // SAFETY: como em `files_proc`.
    unsafe {
        match m {
            wm::INITDIALOG => {
                for n in &(*f).names {
                    tell(h, font::NAME, 0x180, 0, ended(n).as_ptr() as isize);
                }
                for n in ["Normal", "Itálico", "Negrito", "Negrito itálico"] {
                    tell(h, font::STYLE, 0x180, 0, utf16(n).as_ptr() as isize);
                }
                for n in [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72] {
                    tell(h, font::SIZE, 0x143, 0, utf16(&alloc::format!("{n}")).as_ptr() as isize);
                }
                tell(h, font::NAME, 0x186, (*f).name, 0);
                tell(h, font::STYLE, 0x186, usize::from((*f).bold) * 2 + usize::from((*f).italic), 0);
                SetDlgItemInt(h, font::SIZE, (*f).points as u32, 0);
                CheckDlgButton(h, font::STRIKE, (*f).strike.into());
                CheckDlgButton(h, font::UNDERLINE, (*f).underline.into());
                if !(*f).effects {
                    window::ShowWindow(GetDlgItem(h, font::STRIKE), 0);
                    window::ShowWindow(GetDlgItem(h, font::UNDERLINE), 0);
                }
                (*f).show(h);
                1
            }
            wm::COMMAND => {
                let (id, code) = ((w & 0xffff) as i32, w >> 16);
                match (id, code) {
                    (1, _) => _ = EndDialog(h, 1),
                    (2, _) => _ = EndDialog(h, 0),
                    (font::NAME | font::STYLE, 1) | (font::STRIKE | font::UNDERLINE, 0) | (font::SIZE, 1 | 5) => {
                        let style = tell(h, font::STYLE, 0x188, 0, 0).max(0);
                        let size = match code {
                            // A escolha na lista ainda não chegou ao campo.
                            1 if id == font::SIZE => {
                                let mut t = [0u16; 16];
                                let i = tell(h, font::SIZE, 0x147, 0, 0) as usize;
                                tell(h, font::SIZE, 0x148, i, t.as_mut_ptr() as isize);
                                alloc::string::String::from_utf16_lossy(apoio::wstr(t.as_ptr())).parse().unwrap_or(0)
                            }
                            _ => GetDlgItemInt(h, font::SIZE, null_mut(), 0) as i32,
                        };
                        let f = &mut *f;
                        f.name = tell(h, font::NAME, 0x188, 0, 0).max(0) as usize;
                        (f.bold, f.italic) = (style & 2 != 0, style & 1 != 0);
                        f.strike = IsDlgButtonChecked(h, font::STRIKE) != 0;
                        f.underline = IsDlgButtonChecked(h, font::UNDERLINE) != 0;
                        if (1..=400).contains(&size) {
                            f.points = size;
                        }
                        f.show(h);
                    }
                    _ => return 0,
                }
                1
            }
            _ => 0,
        }
    }
}
unsafe fn font_dialog(c: *mut FontChooser, ansi: bool) -> i32 {
    const FACE: usize = 28;
    ERROR.store(0, Ordering::Relaxed);
    // SAFETY: contrato das funções que chamam esta: LOGFONT com a face no fim.
    unsafe {
        let c = &mut *c;
        let mut names: Vec<Vec<u16>> = state().fonts.list().into_iter().map(|f| f.0).collect();
        names.sort();
        names.dedup();
        if c.flags & cf::FIXED_ONLY != 0 {
            let fixed = ["Courier", "Consol", "Mono", "Fixed", "Terminal"];
            names.retain(|n| fixed.iter().any(|f| alloc::string::String::from_utf16_lossy(n).contains(f)));
        }
        let mut f = FontState {
            names,
            name: 0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            points: 10,
            effects: c.flags & cf::EFFECTS != 0,
            sample: 0,
        };
        if c.flags & cf::INIT != 0 {
            let old = c.font;
            let face = old.add(FACE);
            let face = if ansi { widen(face) } else { apoio::wstr(face.cast()).to_vec() };
            f.name = f.names.iter().position(|n| same_text(n, &face)).unwrap_or(0);
            f.bold = old.add(16).cast::<i32>().read() > 500;
            (f.italic, f.underline, f.strike) =
                (old.add(20).read() != 0, old.add(21).read() != 0, old.add(22).read() != 0);
            let height = old.cast::<i32>().read();
            if height != 0 {
                f.points = ((height.saturating_abs().min(4096) * 72 + 48) / 96).max(1);
            }
        }
        let list = ws::TABSTOP | ws::VSCROLL | ws::BORDER | 1;
        let t = template(
            "Fonte",
            270,
            176,
            &[
                ("Static", 0, [6, 6, 80, 9], u16::MAX, "&Fonte:"),
                ("ListBox", list, [6, 17, 104, 84], font::NAME as u16, ""),
                ("Static", 0, [116, 6, 50, 9], u16::MAX, "&Estilo:"),
                ("ListBox", list & !ws::VSCROLL, [116, 17, 62, 44], font::STYLE as u16, ""),
                ("Static", 0, [182, 6, 34, 9], u16::MAX, "&Tamanho:"),
                ("ComboBox", ws::TABSTOP | ws::VSCROLL | 1, [184, 17, 28, 84], font::SIZE as u16, ""),
                ("Button", CHECK, [116, 68, 62, 11], font::STRIKE as u16, "&Riscado"),
                ("Button", CHECK, [116, 82, 62, 11], font::UNDERLINE as u16, "&Sublinhado"),
                ("Static", 0x201 | ws::BORDER, [6, 108, 258, 60], font::SAMPLE as u16, "AaBbYyZz 0123 ção"),
                ("Button", DEFAULT, [216, 16, 48, 14], OK as u16, "OK"),
                ("Button", BUTTON, [216, 34, 48, 14], CANCEL as u16, "Cancelar"),
            ],
        );
        let ok = show(c.owner, &t, font_proc, &mut f) == 1;
        gdi::DeleteObject(f.sample);
        if !ok {
            return 0;
        }
        let out = c.font;
        out.write_bytes(0, FACE);
        out.cast::<i32>().write(-(f.points * 96 / 72));
        out.add(16).cast::<i32>().write(if f.bold { 700 } else { 400 });
        for (i, on) in [f.italic, f.underline, f.strike].into_iter().enumerate() {
            out.add(20 + i).write(on.into());
        }
        let name = f.names.get(f.name).cloned().unwrap_or_default();
        if ansi {
            copy(&narrow(&name), out.add(FACE), 32);
        } else {
            copy(&name, out.add(FACE).cast::<u16>(), 32);
        }
        c.points = f.points * 10;
        c.kind = 0x2000 | if f.bold { 0x100 } else { 0 } | if f.italic { 0x200 } else { 0 };
        1
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ChooseFontW(c: *mut FontChooser) -> i32 {
    // SAFETY: contrato da função.
    unsafe { font_dialog(c, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ChooseFontA(c: *mut FontChooser) -> i32 {
    // SAFETY: idem.
    unsafe { font_dialog(c, true) }
}

// ---- cor ----

/// CHOOSECOLOR.
#[repr(C)]
pub struct ColorChooser {
    size: u32,
    owner: Hwnd,
    instance: usize,
    color: u32,
    custom: *mut [u32; 16],
    flags: u32,
}
struct ColorState {
    color: u32,
    custom: [u32; 16],
}
/// Números dos quadrados de cor: os prontos, os do programa e o da escolha atual.
const READY: u16 = 200;
const CUSTOM: u16 = 300;
const CHOSEN: u16 = 400;
const CHANNELS: i32 = 410;
/// As prontas: oito matizes, em seis tons, em 0x00BBGGRR.
fn ready(i: usize) -> u32 {
    const HUES: [[u32; 3]; 8] =
        [[255, 0, 0], [255, 128, 0], [255, 255, 0], [0, 200, 0], [0, 200, 200], [0, 0, 255], [160, 0, 255], [0, 0, 0]];
    let [r, g, b] = HUES[i % 8];
    let row = i as u32 / 8;
    if i % 8 == 7 {
        return row * 51 * 0x01_0101;
    }
    let tone = |v: u32| match row {
        0 => v + (255 - v) * 3 / 4,
        1 => v + (255 - v) / 2,
        2 => v,
        n => v * (6 - n) / 4,
    };
    tone(r) | tone(g) << 8 | tone(b) << 16
}
extern "system" fn color_proc(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let c = own::<ColorState>(h, m, l);
    if c.is_null() {
        return 0;
    }
    // SAFETY: como em `files_proc`.
    let c = unsafe { &mut *c };
    let of = |c: &ColorState, id: u16| match id {
        READY..248 => Some(ready(usize::from(id - READY))),
        CUSTOM..316 => Some(c.custom[usize::from(id - CUSTOM)]),
        CHOSEN => Some(c.color),
        _ => None,
    };
    match m {
        wm::INITDIALOG => {
            let first = c.color;
            for i in 0..3 {
                SetDlgItemInt(h, CHANNELS + i, first >> (8 * i) & 0xff, 0);
            }
            1
        }
        wm::DRAWITEM => {
            // SAFETY: contrato da mensagem.
            let item = unsafe { &*(l as *const Drawn) };
            let v = of(c, item.id as u16).unwrap_or(0);
            let r = item.area;
            color(item.dc, &r, 0x80_8080);
            let inside = Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 };
            // `color` recebe RGB, e o programa, BGR.
            color(item.dc, &inside, (v & 0xff) << 16 | v & 0xff00 | v >> 16 & 0xff);
            1
        }
        wm::COMMAND => {
            let (id, code) = ((w & 0xffff) as u16, w >> 16);
            match id {
                1 => _ = EndDialog(h, 1),
                2 => _ = EndDialog(h, 0),
                CHOSEN => {}
                _ if i32::from(id) >= CHANNELS && i32::from(id) < CHANNELS + 3 => {
                    if code == 0x300 {
                        // SAFETY: sem saída opcional.
                        let part = |i: i32| unsafe { GetDlgItemInt(h, CHANNELS + i, null_mut(), 0) }.min(255);
                        c.color = part(0) | part(1) << 8 | part(2) << 16;
                        controls::repaint(GetDlgItem(h, CHOSEN.into()));
                    }
                }
                _ => {
                    let Some(v) = of(c, id) else { return 0 };
                    for i in 0..3 {
                        SetDlgItemInt(h, CHANNELS + i, v >> (8 * i) & 0xff, 0);
                    }
                }
            }
            1
        }
        _ => 0,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ChooseColorW(c: *mut ColorChooser) -> i32 {
    ERROR.store(0, Ordering::Relaxed);
    // SAFETY: contrato da função.
    let c = unsafe { &mut *c };
    const INIT: u32 = 1;
    let mut s = ColorState {
        color: if c.flags & INIT != 0 { c.color & 0xff_ffff } else { 0 },
        // SAFETY: idem: dezesseis cores do programa.
        custom: if c.custom.is_null() { [0xff_ffff; 16] } else { unsafe { c.custom.read() } },
    };
    let mut items: Vec<Item> = Vec::new();
    for i in 0..48 {
        items.push(("Button", OWNER_DRAWN, [6 + (i % 8) * 16, 6 + (i / 8) * 14, 14, 12], READY + i as u16, ""));
    }
    for i in 0..16 {
        items.push(("Button", OWNER_DRAWN, [6 + (i % 8) * 16, 96 + (i / 8) * 14, 14, 12], CUSTOM + i as u16, ""));
    }
    items.push(("Button", OWNER_DRAWN, [146, 6, 60, 30], CHOSEN, ""));
    for (i, name) in ["&Vermelho:", "V&erde:", "&Azul:"].into_iter().enumerate() {
        let y = 44 + i as i16 * 18;
        items.push(("Static", 0, [146, y + 2, 34, 10], u16::MAX, name));
        items.push(("Edit", FIELD | 0x2000, [182, y, 24, 13], CHANNELS as u16 + i as u16, ""));
    }
    items.push(("Button", DEFAULT, [146, 104, 28, 14], OK as u16, "OK"));
    items.push(("Button", BUTTON, [178, 104, 34, 14], CANCEL as u16, "Cancelar"));
    if show(c.owner, &template("Cor", 218, 128, &items), color_proc, &mut s) != 1 {
        return 0;
    }
    c.color = s.color;
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ChooseColorA(c: *mut ColorChooser) -> i32 {
    // SAFETY: idem: a estrutura não tem textos que usemos.
    unsafe { ChooseColorW(c) }
}

// ---- localizar e substituir ----

mod fr {
    pub const DOWN: u32 = 1;
    pub const WHOLE_WORD: u32 = 2;
    pub const MATCH_CASE: u32 = 4;
    pub const FIND_NEXT: u32 = 8;
    pub const REPLACE: u32 = 0x10;
    pub const REPLACE_ALL: u32 = 0x20;
    pub const CLOSED: u32 = 0x40;
    pub const NO_DIRECTION: u32 = 0x400 | 0x4000;
    pub const NO_CASE: u32 = 0x800 | 0x8000;
    pub const NO_WORD: u32 = 0x1000 | 0x1_0000;
}
/// FINDREPLACE.
#[repr(C)]
pub struct Finder {
    size: u32,
    owner: Hwnd,
    instance: usize,
    flags: u32,
    what: usize,
    with: usize,
    what_cap: u16,
    with_cap: u16,
    data: usize,
    hook: usize,
    template: usize,
}
const ANSI: isize = 1;
mod find {
    pub const WHAT: i32 = 0x480;
    pub const WITH: i32 = 0x481;
    pub const WORD: i32 = 0x410;
    pub const CASE: i32 = 0x411;
    pub const UP: i32 = 0x420;
    pub const DOWN: i32 = 0x421;
    pub const REPLACE: i32 = 0x400;
    pub const ALL: i32 = 0x401;
}
/// Põe na estrutura do programa o que está no diálogo e o avisa.
unsafe fn report(h: Hwnd, f: *mut Finder, ansi: bool, action: u32) {
    let checked = |id: i32, flag: u32| if IsDlgButtonChecked(h, id) != 0 { flag } else { 0 };
    // SAFETY: contrato de FindText: a estrutura vive enquanto o diálogo existir.
    unsafe {
        let actions = fr::DOWN | fr::WHOLE_WORD | fr::MATCH_CASE | fr::FIND_NEXT | fr::REPLACE | fr::REPLACE_ALL;
        (*f).flags = (*f).flags & !(actions | fr::CLOSED)
            | action
            | checked(find::WORD, fr::WHOLE_WORD)
            | checked(find::CASE, fr::MATCH_CASE)
            | if GetDlgItem(h, find::DOWN) == 0 { fr::DOWN } else { checked(find::DOWN, fr::DOWN) };
        for (id, to, cap) in [(find::WHAT, (*f).what, (*f).what_cap), (find::WITH, (*f).with, (*f).with_cap)] {
            if GetDlgItem(h, id) != 0 && to != 0 {
                let t = item_text(h, id);
                if ansi {
                    copy(&narrow(&t), to as *mut u8, cap.into());
                } else {
                    copy(&t, to as *mut u16, cap.into());
                }
            }
        }
        let m = misc::RegisterWindowMessageW(utf16("commdlg_FindReplace").as_ptr());
        send::send((*f).owner, m, 0, f as isize);
    }
}
extern "system" fn find_proc(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    // A estrutura é alinhada, e o bit baixo diz se os textos são ANSI.
    let raw = own::<u8>(h, m, l) as isize;
    let (f, ansi) = ((raw & !ANSI) as *mut Finder, raw & ANSI != 0);
    if f.is_null() {
        return 0;
    }
    // SAFETY: como em `report`.
    unsafe {
        match m {
            wm::INITDIALOG => {
                let text = |p: usize| if ansi { widen(p as *const u8) } else { apoio::wstr(p as *const u16).to_vec() };
                let flags = (*f).flags;
                put_text(h, find::WHAT, &text((*f).what));
                put_text(h, find::WITH, &text((*f).with));
                CheckDlgButton(h, find::WORD, (flags & fr::WHOLE_WORD != 0).into());
                CheckDlgButton(h, find::CASE, (flags & fr::MATCH_CASE != 0).into());
                let way = if flags & fr::DOWN != 0 { find::DOWN } else { find::UP };
                CheckDlgButton(h, way, 1);
                for (ids, no) in [
                    (&[find::WORD][..], fr::NO_WORD),
                    (&[find::CASE], fr::NO_CASE),
                    (&[find::UP, find::DOWN], fr::NO_DIRECTION),
                ] {
                    if flags & no != 0 {
                        ids.iter().for_each(|&id| _ = window::EnableWindow(GetDlgItem(h, id), 0));
                    }
                }
                enable_find(h);
                1
            }
            wm::COMMAND => {
                match (w & 0xffff) as i32 {
                    1 => report(h, f, ansi, fr::FIND_NEXT),
                    2 => {
                        report(h, f, ansi, fr::CLOSED);
                        window::DestroyWindow(h);
                    }
                    find::REPLACE => report(h, f, ansi, fr::REPLACE),
                    find::ALL => report(h, f, ansi, fr::REPLACE_ALL),
                    find::WHAT if w >> 16 == 0x300 => enable_find(h),
                    _ => return 0,
                }
                1
            }
            _ => 0,
        }
    }
}
/// Não se procura um texto vazio.
fn enable_find(h: Hwnd) {
    let some = window::GetWindowTextLengthW(GetDlgItem(h, find::WHAT)) > 0;
    for id in [OK as i32, find::REPLACE, find::ALL] {
        window::EnableWindow(GetDlgItem(h, id), some.into());
    }
}
unsafe fn find_dialog(f: *mut Finder, replace: bool, ansi: isize) -> Hwnd {
    ERROR.store(0, Ordering::Relaxed);
    let what: [Item; 2] = [
        ("Static", 0, [6, 9, 42, 10], u16::MAX, "&Localizar:"),
        ("Edit", FIELD, [50, 7, 124, 13], find::WHAT as u16, ""),
    ];
    let with: [Item; 2] = [
        ("Static", 0, [6, 27, 42, 10], u16::MAX, "Trocar p&or:"),
        ("Edit", FIELD, [50, 25, 124, 13], find::WITH as u16, ""),
    ];
    let checks: [Item; 2] = [
        ("Button", CHECK, [6, 44, 90, 11], find::WORD as u16, "Só palavra &inteira"),
        ("Button", CHECK, [6, 58, 90, 11], find::CASE as u16, "Diferenciar &maiúsculas"),
    ];
    let directions: [Item; 2] = [
        ("Button", ws::TABSTOP | ws::GROUP | 9, [104, 44, 34, 11], find::UP as u16, "A&cima"),
        ("Button", 9, [140, 44, 38, 11], find::DOWN as u16, "A&baixo"),
    ];
    let next: Item = ("Button", DEFAULT | ws::GROUP, [180, 6, 66, 14], OK as u16, "Localizar &próxima");
    let replaces: [Item; 2] = [
        ("Button", BUTTON, [180, 24, 66, 14], find::REPLACE as u16, "&Substituir"),
        ("Button", BUTTON, [180, 42, 66, 14], find::ALL as u16, "Substituir &tudo"),
    ];
    let cancel: Item = ("Button", BUTTON, [180, if replace { 60 } else { 24 }, 66, 14], CANCEL as u16, "Cancelar");
    // A ordem é a da tecla Tab.
    let items = if replace {
        [&what[..], &with, &checks, &[next], &replaces, &[cancel]].concat()
    } else {
        [&what[..], &checks, &directions, &[next, cancel]].concat()
    };
    let t = template(if replace { "Substituir" } else { "Localizar" }, 252, 80, &items);
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let h = CreateDialogIndirectParamW(
            0,
            t.as_ptr().cast(),
            (*f).owner,
            find_proc as *const () as usize,
            f as isize | ansi,
        );
        window::ShowWindow(h, 5);
        h
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindTextW(f: *mut Finder) -> Hwnd {
    // SAFETY: contrato da função.
    unsafe { find_dialog(f, false, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindTextA(f: *mut Finder) -> Hwnd {
    // SAFETY: idem.
    unsafe { find_dialog(f, false, ANSI) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReplaceTextW(f: *mut Finder) -> Hwnd {
    // SAFETY: idem.
    unsafe { find_dialog(f, true, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReplaceTextA(f: *mut Finder) -> Hwnd {
    // SAFETY: idem.
    unsafe { find_dialog(f, true, ANSI) }
}

// ---- impressão ----

/// PRINTDLG e PAGESETUPDLG começam iguais: tamanho e janela dona.
unsafe fn no_printer(p: *const [usize; 2], quiet: bool) -> i32 {
    ERROR.store(NO_PRINTER, Ordering::Relaxed);
    if !quiet {
        // SAFETY: contrato das funções que chamam esta.
        let owner = unsafe { (*p)[1] };
        // SAFETY: textos locais.
        unsafe {
            MessageBoxW(owner, utf16("Não há nenhuma impressora.").as_ptr(), utf16("Imprimir").as_ptr(), WARNING)
        };
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PrintDlgW(p: *const [usize; 2]) -> i32 {
    // PRINTDLG é compactada só em 32 bits; as marcas ficam em 40.
    const RETURN_DEFAULT: u32 = 0x400;
    // SAFETY: contrato da função.
    unsafe { no_printer(p, p.byte_add(40).cast::<u32>().read() & RETURN_DEFAULT != 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PrintDlgA(p: *const [usize; 2]) -> i32 {
    // SAFETY: idem.
    unsafe { PrintDlgW(p) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PrintDlgExW(_: *const [usize; 2]) -> u32 {
    ERROR.store(NO_PRINTER, Ordering::Relaxed);
    0x8000_4005
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PageSetupDlgW(p: *const [usize; 2]) -> i32 {
    const RETURN_DEFAULT: u32 = 0x400;
    // SAFETY: idem.
    unsafe { no_printer(p, p.byte_add(32).cast::<u32>().read() & RETURN_DEFAULT != 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PageSetupDlgA(p: *const [usize; 2]) -> i32 {
    // SAFETY: idem.
    unsafe { PageSetupDlgW(p) }
}
const UNKNOWN_PRINTER: u32 = 1801;
fn unknown() -> i32 {
    fail(UNKNOWN_PRINTER)
}
constant! {
    StartDocW(usize, usize) -> i32 = unknown().min(-1);
    StartDocA(usize, usize) -> i32 = unknown().min(-1);
    EndDoc(usize) -> i32 = unknown().min(-1);
    StartPage(usize) -> i32 = unknown().min(-1);
    EndPage(usize) -> i32 = unknown().min(-1);
    AbortDoc(usize) -> i32 = unknown().min(-1);
    SetAbortProc(usize, usize) -> i32 = 1;
    OpenPrinterW(usize, usize, usize) -> i32 = unknown();
    OpenPrinterA(usize, usize, usize) -> i32 = unknown();
    ClosePrinter(usize) -> i32 = 1;
    GetDefaultPrinterW(usize, usize) -> i32 = fail(2);
    GetDefaultPrinterA(usize, usize) -> i32 = fail(2);
    DocumentPropertiesW(usize, usize, usize, usize, usize, u32) -> i32 = unknown().min(-1);
    DocumentPropertiesA(usize, usize, usize, usize, usize, u32) -> i32 = unknown().min(-1);
    DeviceCapabilitiesW(usize, usize, u16, usize, usize) -> i32 = unknown().min(-1);
    DeviceCapabilitiesA(usize, usize, u16, usize, usize) -> i32 = unknown().min(-1);
    GetPrinterW(usize, u32, usize, u32, usize) -> i32 = unknown();
    GetPrinterA(usize, u32, usize, u32, usize) -> i32 = unknown();
}
macro_rules! enum_printers {
    ($($name:ident)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(
            _: u32, _: usize, _: u32, _: usize, _: u32, need: *mut u32, count: *mut u32,
        ) -> i32 {
            // SAFETY: contrato da função: a lista é vazia.
            unsafe {
                need.write(0);
                count.write(0);
            }
            1
        }
    )*};
}
enum_printers! { EnumPrintersW EnumPrintersA }

/// O "Sobre" pronto da `shell32`, que o pede a esta DLL. O nome pode trazer, depois de `#`, a
/// primeira linha do texto.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FusaoShellAbout(owner: Hwnd, name: *const u16, other: *const u16) -> i32 {
    // SAFETY: contrato da função.
    let (name, other) = unsafe { (apoio::wstr(name), apoio::wstr(other)) };
    let mut parts = name.splitn(2, |&c| c == u16::from(b'#'));
    let title = parts.next().unwrap_or(&[]);
    let line = parts.next().unwrap_or(title);
    let system = wide(concat!("\n\nFusão ", env!("CARGO_PKG_VERSION")).as_bytes());
    let text = [line, &[10][..], other, &system].concat();
    // SAFETY: textos locais.
    unsafe { MessageBoxW(owner, ended(&text).as_ptr(), ended(title).as_ptr(), 0x40) };
    1
}
