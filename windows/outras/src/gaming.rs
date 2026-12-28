//! `Windows.Gaming.Input`: a forma mais nova de ler controles de jogo, um objeto do Windows
//! Runtime. É a única parte dele que existe.
//!
//! Há no máximo quatro controles, e cada um é um objeto fixo, que não precisa ser contado. O
//! mesmo objeto é o `Gamepad`, com botões de nomes conhecidos, e o `RawGameController`, com
//! botões numerados. Vibração, fones e bateria não existem.

use crate::com::{Id, NO_INTERFACE, POINTER, This, UNKNOWN, Unknown, count, give, guid};
use crate::sound::{Locked, Player, follow};
use alloc::sync::Arc;
use alloc::vec::Vec;
use apoio::pad::{self, PADS, Pad};
use apoio::wstr;
use core::ptr::{from_ref, null};

const CLASS_NOT_REGISTERED: u32 = 0x8004_0154;
const OUT_OF_BOUNDS: u32 = 0x8000_000b;
const NOT_CONNECTED: u32 = 0x8007_048f;
const NOT_IMPLEMENTED: u32 = 0x8000_4001;

const INSPECTABLE: [u8; 16] = guid(0xaf86e2e0_b12d_4c6a_9c5a_d7aa65101e90);
/// Quem o tem pode ser usado de qualquer thread sem intermediários.
const AGILE: [u8; 16] = guid(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);
const PAD_STATICS: [u8; 16] = guid(0x8bbce529_d49c_39e9_9560_e47dde96b7c8);
const PAD_STATICS_2: [u8; 16] = guid(0x42676dc5_0856_47c4_9213_b395504c3a3c);
const RAW_STATICS: [u8; 16] = guid(0xeb8d0792_e95a_4b19_afc7_0a59f8bf759e);
const PAD_VIEW: [u8; 16] = guid(0xeb97bb69_09c9_5a99_86b2_3e36085284d4);
const RAW_VIEW: [u8; 16] = guid(0x779cc322_40c0_55c1_8dc5_cc6e3afe02cf);
/// Interfaces de um controle, na ordem de `Controller`.
const CONTROLLER: [[u8; 16]; 6] = [
    guid(0xbc7bb43c_0a69_3903_9e9d_a50f86a45de5), // IGamepad
    guid(0x3c1689bd_5915_4245_b0c0_c89fae0308ff), // IGamepad2
    guid(0x7cad6d91_a7e1_4f71_9a78_33e9c5dfea62), // IRawGameController
    guid(0x43c0c035_bb73_4756_a787_3ed6bea617bd), // IRawGameController2
    guid(0x1baf6522_5f64_42c5_8267_b9fe2215bfbd), // IGameController
    guid(0xdcecc681_3963_4da6_955d_553f3b6f6161), // IGameControllerBatteryInfo
];

type Get<T> = unsafe extern "system" fn(This, *mut T) -> u32;
type Add = unsafe extern "system" fn(This, usize, *mut i64) -> u32;
type Remove = unsafe extern "system" fn(This, i64) -> u32;

/// O começo de toda interface do Windows Runtime.
#[repr(C)]
struct Inspectable {
    base: Unknown,
    ids: unsafe extern "system" fn(This, *mut u32, *mut usize) -> u32,
    name: Get<usize>,
    trust: Get<i32>,
}
type Query = unsafe extern "system" fn(This, Id, *mut usize) -> u32;
const fn inspectable(query: Query) -> Inspectable {
    Inspectable { base: Unknown { query, add: count, release: count }, ids: no_ids, name: missing, trust }
}
unsafe extern "system" fn no_ids(_: This, n: *mut u32, out: *mut usize) -> u32 {
    // SAFETY: contrato de `GetIids`.
    unsafe {
        give(n, 0, 0);
        give(out, 0, 0)
    }
}
unsafe extern "system" fn trust(_: This, out: *mut i32) -> u32 {
    // SAFETY: contrato de `GetTrustLevel`; 0 é a confiança comum.
    unsafe { give(out, 0, 0) }
}
/// O que não existe: devolve nada e diz que não há.
unsafe extern "system" fn missing(_: This, out: *mut usize) -> u32 {
    // SAFETY: contrato de quem chama: `out` recebe um ponteiro.
    unsafe { give(out, 0, NOT_IMPLEMENTED) }
}
/// Avisos que nunca acontecem.
unsafe extern "system" fn never(_: This, _: usize, token: *mut i64) -> u32 {
    // SAFETY: contrato de quem chama.
    unsafe { give(token, 0, 0) }
}
unsafe extern "system" fn forget(_: This, _: i64) -> u32 {
    0
}
unsafe fn wants(id: Id, any: &[[u8; 16]]) -> bool {
    // SAFETY: contrato de `QueryInterface`.
    unsafe { *id == UNKNOWN || *id == INSPECTABLE || *id == AGILE || any.contains(&*id) }
}

// O controle.

#[repr(C)]
struct Reading {
    time: u64,
    buttons: u32,
    /// Gatilhos, alavanca esquerda e direita.
    axes: [f64; 6],
}
#[repr(C)]
struct GamepadTable {
    base: Inspectable,
    vibration: Get<[f64; 4]>,
    vibrate: unsafe extern "system" fn(This, *const [f64; 4]) -> u32,
    read: Get<Reading>,
}
#[repr(C)]
struct Gamepad2Table {
    base: Inspectable,
    label: unsafe extern "system" fn(This, u32, *mut i32) -> u32,
}
#[repr(C)]
struct RawTable {
    base: Inspectable,
    axes: Get<i32>,
    buttons: Get<i32>,
    motors: Get<usize>,
    product: Get<u16>,
    vendor: Get<u16>,
    switches: Get<i32>,
    label: unsafe extern "system" fn(This, i32, *mut i32) -> u32,
    read: unsafe extern "system" fn(This, u32, *mut u8, u32, *mut i32, u32, *mut f64, *mut u64) -> u32,
    kind: unsafe extern "system" fn(This, i32, *mut i32) -> u32,
}
#[repr(C)]
struct Raw2Table {
    base: Inspectable,
    haptics: Get<usize>,
    id: Get<usize>,
    name: Get<usize>,
}
#[repr(C)]
struct CommonTable {
    base: Inspectable,
    events: [(Add, Remove); 3],
    headset: Get<usize>,
    wireless: Get<u8>,
    user: Get<usize>,
}
#[repr(C)]
struct BatteryTable {
    base: Inspectable,
    report: Get<usize>,
}
#[repr(C)]
struct Controller {
    pad: &'static GamepadTable,
    pad2: &'static Gamepad2Table,
    raw: &'static RawTable,
    raw2: &'static Raw2Table,
    common: &'static CommonTable,
    battery: &'static BatteryTable,
}
const INTERFACES: usize = size_of::<Controller>() / size_of::<usize>();
const _: () = assert!(INTERFACES == CONTROLLER.len());

static CONTROLLERS: [Controller; PADS] = [const {
    Controller {
        pad: &GamepadTable { base: inspectable(query_controller), vibration: still, vibrate, read },
        pad2: &Gamepad2Table { base: inspectable(query_controller), label },
        raw: &RawTable {
            base: inspectable(query_controller),
            axes: axis_count,
            buttons: button_count,
            motors: no_motors,
            product,
            vendor,
            switches: switch_count,
            label: raw_label,
            read: raw_read,
            kind: switch_kind,
        },
        raw2: &Raw2Table { base: inspectable(query_controller), haptics: missing, id: place_name, name: display_name },
        common: &CommonTable {
            base: inspectable(query_controller),
            events: [(never, forget); 3],
            headset: nothing,
            wireless,
            user: missing,
        },
        battery: &BatteryTable { base: inspectable(query_controller), report: nothing },
    }
}; PADS];

/// De qual controle é uma das interfaces.
fn place(this: This) -> usize {
    (this.addr() - from_ref(&CONTROLLERS).addr()) / size_of::<Controller>()
}
fn interface(place: usize, which: usize) -> usize {
    from_ref(&CONTROLLERS[place]).addr() + which * size_of::<usize>()
}
const PAD: usize = 0;
const RAW: usize = 2;

unsafe extern "system" fn query_controller(this: This, id: Id, out: *mut usize) -> u32 {
    if out.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de `QueryInterface`.
    unsafe {
        let which = CONTROLLER.iter().position(|c| *c == *id).or(wants(id, &[]).then_some(0));
        out.write(which.map_or(0, |w| interface(place(this), w)));
        if which.is_some() { 0 } else { NO_INTERFACE }
    }
}
/// Um valor que pode não haver, sem que isso seja um erro.
unsafe extern "system" fn nothing(_: This, out: *mut usize) -> u32 {
    // SAFETY: contrato de quem chama.
    unsafe { give(out, 0, 0) }
}
unsafe extern "system" fn wireless(_: This, out: *mut u8) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, 0, 0) }
}
unsafe extern "system" fn still(_: This, out: *mut [f64; 4]) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, [0.0; 4], 0) }
}
unsafe extern "system" fn vibrate(_: This, _: *const [f64; 4]) -> u32 {
    0
}

/// Botões do XInput, na ordem dos bits de `GamepadButtons`, com o rótulo de cada um. A ordem
/// também numera os botões do `RawGameController`, que põe o direcional à parte.
const BUTTONS: [(u16, i32); 14] = [
    (0x0010, 3), // Menu
    (0x0020, 4), // View
    (0x1000, 9), // A, B, X e Y
    (0x2000, 10),
    (0x4000, 11),
    (0x8000, 12),
    (0x0001, 5), // direcional: cima, baixo, esquerda e direita
    (0x0002, 6),
    (0x0004, 7),
    (0x0008, 8),
    (0x0100, 13), // botões de cima
    (0x0200, 16),
    (0x0040, 15), // alavancas
    (0x0080, 18),
];
const HAT: core::ops::Range<usize> = 6..10;
fn raw_button(i: usize) -> Option<(u16, i32)> {
    BUTTONS.iter().enumerate().filter(|(i, _)| !HAT.contains(i)).nth(i).map(|(_, b)| *b)
}

/// De -1 a 1.
fn stick(v: i16) -> f64 {
    (f64::from(v) / 32767.0).max(-1.0)
}
fn current(this: This) -> Option<Pad> {
    pad::all()[place(this)]
}

unsafe extern "system" fn read(this: This, out: *mut Reading) -> u32 {
    // Um controle que saiu fica como se estivesse solto, como no Windows.
    let p = current(this).unwrap_or_default();
    let bit = |(i, (b, _)): (usize, &(u16, i32))| if p.buttons & b != 0 { 1 << i } else { 0 };
    let buttons = BUTTONS.iter().enumerate().map(bit).sum();
    let ([l, r], [a, b, c, d]) = (p.triggers.map(|t| f64::from(t) / 255.0), p.sticks.map(stick));
    // SAFETY: contrato da função.
    unsafe { give(out, Reading { time: p.time, buttons, axes: [l, r, a, b, c, d] }, 0) }
}
unsafe extern "system" fn label(_: This, button: u32, out: *mut i32) -> u32 {
    let label = BUTTONS.get(button.trailing_zeros() as usize).map_or(0, |b| b.1);
    // SAFETY: idem.
    unsafe { give(out, label, 0) }
}
unsafe extern "system" fn axis_count(_: This, out: *mut i32) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, 6, 0) }
}
unsafe extern "system" fn button_count(_: This, out: *mut i32) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, (BUTTONS.len() - HAT.len()) as i32, 0) }
}
unsafe extern "system" fn switch_count(_: This, out: *mut i32) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, 1, 0) }
}
unsafe extern "system" fn no_motors(_: This, out: *mut usize) -> u32 {
    // SAFETY: idem; uma lista vazia serve para qualquer tipo de item.
    unsafe { give(out, view(RAW_LIST, 0), 0) }
}
unsafe extern "system" fn product(this: This, out: *mut u16) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, current(this).map_or(0, |p| p.product), 0) }
}
unsafe extern "system" fn vendor(this: This, out: *mut u16) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, current(this).map_or(0, |p| p.vendor), 0) }
}
unsafe extern "system" fn raw_label(_: This, i: i32, out: *mut i32) -> u32 {
    let label = usize::try_from(i).ok().and_then(raw_button).map_or(0, |b| b.1);
    // SAFETY: idem.
    unsafe { give(out, label, 0) }
}
unsafe extern "system" fn switch_kind(_: This, _: i32, out: *mut i32) -> u32 {
    const EIGHT_WAY: i32 = 2;
    // SAFETY: idem.
    unsafe { give(out, EIGHT_WAY, 0) }
}
/// Posição do direcional: 0 solto, 1 para cima e, no sentido do relógio, até 8.
fn hat(buttons: u16) -> i32 {
    let y = i32::from(buttons & 1 != 0) - i32::from(buttons & 2 != 0);
    let x = i32::from(buttons & 8 != 0) - i32::from(buttons & 4 != 0);
    match (x, y) {
        (0, 1) => 1,
        (1, 1) => 2,
        (1, 0) => 3,
        (1, -1) => 4,
        (0, -1) => 5,
        (-1, -1) => 6,
        (-1, 0) => 7,
        (-1, 1) => 8,
        _ => 0,
    }
}
unsafe extern "system" fn raw_read(
    this: This,
    buttons: u32,
    to_buttons: *mut u8,
    switches: u32,
    to_switches: *mut i32,
    axes: u32,
    to_axes: *mut f64,
    time: *mut u64,
) -> u32 {
    let p = current(this).unwrap_or_default();
    let [a, b, c, d] = p.sticks.map(|s| f64::midpoint(stick(s), 1.0));
    let [l, r] = p.triggers.map(|t| f64::from(t) / 255.0);
    // SAFETY: contrato da função: cada lista tem o tamanho informado.
    unsafe {
        for i in 0..buttons as usize {
            let down = raw_button(i).is_some_and(|(b, _)| p.buttons & b != 0);
            to_buttons.add(i).write(down.into());
        }
        for i in 0..switches as usize {
            to_switches.add(i).write(if i == 0 { hat(p.buttons) } else { 0 });
        }
        for i in 0..axes as usize {
            to_axes.add(i).write([a, b, c, d, l, r].get(i).copied().unwrap_or(0.0));
        }
        give(time, p.time, 0)
    }
}

/// Um texto do Windows Runtime que fica na DLL: quem o recebe não o libera nem o altera.
#[repr(C)]
struct Text {
    flags: u32,
    len: u32,
    _reserved: [u32; 2],
    data: *const u16,
}
// SAFETY: só leitura.
unsafe impl Sync for Text {}
const fn text(units: &'static [u16]) -> Text {
    const REFERENCE: u32 = 1;
    Text { flags: REFERENCE, len: units.len() as u32 - 1, _reserved: [0; 2], data: units.as_ptr() }
}
const fn wide<const N: usize>(s: &[u8; N]) -> [u16; N] {
    let (mut out, mut i) = ([0; N], 0);
    while i < N {
        out[i] = s[i] as u16;
        i += 1;
    }
    out
}
static PLACES: [Text; PADS] =
    [text(&wide(b"USB\\0\0")), text(&wide(b"USB\\1\0")), text(&wide(b"USB\\2\0")), text(&wide(b"USB\\3\0"))];
static XBOX: Text = text(&wide(b"Xbox Controller\0"));
static SONY: Text = text(&wide(b"PlayStation Controller\0"));

unsafe extern "system" fn place_name(this: This, out: *mut usize) -> u32 {
    // SAFETY: contrato da função.
    unsafe { give(out, from_ref(&PLACES[place(this)]).addr(), 0) }
}
unsafe extern "system" fn display_name(this: This, out: *mut usize) -> u32 {
    const SONY_VENDOR: u16 = 0x054c;
    let sony = current(this).is_some_and(|p| p.vendor == SONY_VENDOR);
    // SAFETY: idem.
    unsafe { give(out, from_ref(if sony { &SONY } else { &XBOX }).addr(), 0) }
}

// As listas: um objeto fixo para cada conjunto possível de controles.

#[repr(C)]
struct ViewTable {
    base: Inspectable,
    at: unsafe extern "system" fn(This, u32, *mut usize) -> u32,
    size: Get<u32>,
    find: unsafe extern "system" fn(This, usize, *mut u32, *mut u8) -> u32,
    many: unsafe extern "system" fn(This, u32, u32, *mut usize, *mut u32) -> u32,
}
static VIEW: ViewTable =
    ViewTable { base: inspectable(query_view), at: view_at, size: view_size, find: view_find, many: view_many };
const SETS: usize = 1 << PADS;
static VIEWS: [[&ViewTable; SETS]; 2] = [[&VIEW; SETS]; 2];
const PAD_LIST: usize = 0;
const RAW_LIST: usize = 1;

fn view(list: usize, set: usize) -> usize {
    from_ref(&VIEWS[list][set]).addr()
}
/// Qual das listas, e quais controles estão nela.
fn which(this: This) -> (usize, usize) {
    let i = (this.addr() - from_ref(&VIEWS).addr()) / size_of::<usize>();
    (i / SETS, i % SETS)
}
fn items((list, set): (usize, usize)) -> impl Iterator<Item = usize> {
    let kind = if list == PAD_LIST { PAD } else { RAW };
    (0..PADS).filter(move |i| set >> i & 1 != 0).map(move |i| interface(i, kind))
}
fn present() -> usize {
    pad::all().iter().enumerate().filter(|(_, p)| p.is_some()).map(|(i, _)| 1 << i).sum()
}

unsafe extern "system" fn query_view(this: This, id: Id, out: *mut usize) -> u32 {
    if out.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de `QueryInterface`.
    unsafe {
        let ok = wants(id, &[[PAD_VIEW, RAW_VIEW][which(this).0]]);
        out.write(if ok { this.addr() } else { 0 });
        if ok { 0 } else { NO_INTERFACE }
    }
}
unsafe extern "system" fn view_at(this: This, i: u32, out: *mut usize) -> u32 {
    let item = items(which(this)).nth(i as usize);
    // SAFETY: contrato da função.
    unsafe { give(out, item.unwrap_or(0), if item.is_some() { 0 } else { OUT_OF_BOUNDS }) }
}
unsafe extern "system" fn view_size(this: This, out: *mut u32) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, items(which(this)).count() as u32, 0) }
}
unsafe extern "system" fn view_find(this: This, item: usize, at: *mut u32, found: *mut u8) -> u32 {
    let i = items(which(this)).position(|x| x == item);
    // SAFETY: idem.
    unsafe {
        give(at, i.unwrap_or(0) as u32, 0);
        give(found, i.is_some().into(), 0)
    }
}
unsafe extern "system" fn view_many(this: This, first: u32, cap: u32, out: *mut usize, n: *mut u32) -> u32 {
    let mut copied = 0;
    for item in items(which(this)).skip(first as usize).take(cap as usize) {
        // SAFETY: contrato da função: cabem `cap` itens.
        unsafe { out.add(copied as usize).write(item) };
        copied += 1;
    }
    // SAFETY: idem.
    unsafe { give(n, copied, 0) }
}

// As classes: a lista de controles e os avisos de que um chegou ou saiu.

#[repr(C)]
struct ClassTable {
    base: Inspectable,
    added: Add,
    remove_added: Remove,
    removed: Add,
    remove_removed: Remove,
    all: Get<usize>,
    /// Só na classe `RawGameController`; na outra, fica em uma interface própria.
    from: unsafe extern "system" fn(This, This, *mut usize) -> u32,
}
#[repr(C)]
struct FromTable {
    base: Inspectable,
    from: unsafe extern "system" fn(This, This, *mut usize) -> u32,
}
const fn class(list: Get<usize>) -> ClassTable {
    ClassTable {
        base: inspectable(query_class),
        added,
        remove_added: unsubscribe,
        removed,
        remove_removed: unsubscribe,
        all: list,
        from: raw_from,
    }
}
static CLASSES: [&ClassTable; 2] = [&class(pad_list), &class(raw_list)];
static PAD_FROM: &FromTable = &FromTable { base: inspectable(query_class), from: pad_from };

unsafe extern "system" fn query_class(this: This, id: Id, out: *mut usize) -> u32 {
    if out.is_null() {
        return POINTER;
    }
    let raw = this.addr() == from_ref(&CLASSES[RAW_LIST]).addr();
    // SAFETY: contrato de `QueryInterface`.
    unsafe {
        let found = match *id {
            RAW_STATICS if raw => from_ref(&CLASSES[RAW_LIST]).addr(),
            PAD_STATICS if !raw => from_ref(&CLASSES[PAD_LIST]).addr(),
            PAD_STATICS_2 if !raw => from_ref(&PAD_FROM).addr(),
            _ if wants(id, &[]) => this.addr(),
            _ => 0,
        };
        out.write(found);
        if found != 0 { 0 } else { NO_INTERFACE }
    }
}
unsafe extern "system" fn pad_list(_: This, out: *mut usize) -> u32 {
    // SAFETY: contrato da função.
    unsafe { give(out, view(PAD_LIST, present()), 0) }
}
unsafe extern "system" fn raw_list(_: This, out: *mut usize) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, view(RAW_LIST, present()), 0) }
}
/// Todo controle do programa é um dos nossos: não há outra forma de criar um.
unsafe fn convert(controller: This, kind: usize, out: *mut usize) -> u32 {
    let start = from_ref(&CONTROLLERS).addr();
    let ours = (start..start + size_of_val(&CONTROLLERS)).contains(&controller.addr());
    let found = if ours { interface(place(controller), kind) } else { 0 };
    // SAFETY: contrato de quem chama.
    unsafe { give(out, found, if ours { 0 } else { NOT_CONNECTED }) }
}
unsafe extern "system" fn raw_from(_: This, controller: This, out: *mut usize) -> u32 {
    // SAFETY: contrato da função.
    unsafe { convert(controller, RAW, out) }
}
unsafe extern "system" fn pad_from(_: This, controller: This, out: *mut usize) -> u32 {
    // SAFETY: idem.
    unsafe { convert(controller, PAD, out) }
}

/// Uma função do programa a avisar. É um objeto dele, contado.
#[repr(C)]
struct HandlerTable {
    base: Unknown,
    invoke: unsafe extern "system" fn(This, usize, usize) -> u32,
}
struct Handler {
    token: i64,
    object: usize,
    kind: usize,
    arrivals: bool,
}
struct Watch {
    handlers: Vec<Handler>,
    last: i64,
    seen: usize,
}
static WATCH: Locked<Watch> = Locked::new(Watch { handlers: Vec::new(), last: 0, seen: 0 });

/// # Safety
/// `object` é um `HandlerTable` que o programa ainda não liberou.
unsafe fn handler(object: usize) -> (This, &'static HandlerTable) {
    let this = object as This;
    // SAFETY: garantido por quem chama; a tabela é fixa.
    (this, unsafe { &**this.cast::<*const HandlerTable>() })
}

unsafe fn subscribe(this: This, object: usize, arrivals: bool, token: *mut i64) -> u32 {
    if object == 0 || token.is_null() {
        return POINTER;
    }
    let kind = if this.addr() == from_ref(&CLASSES[RAW_LIST]).addr() { RAW } else { PAD };
    // SAFETY: contrato da função: o objeto é nosso até `unsubscribe`.
    unsafe {
        let (this, table) = handler(object);
        (table.base.add)(this);
    }
    let new = WATCH.with(|w| {
        if w.handlers.is_empty() {
            w.seen = present();
        }
        w.last += 1;
        w.handlers.push(Handler { token: w.last, object, kind, arrivals });
        w.last
    });
    follow(Arc::new(Watcher));
    // SAFETY: conferido acima.
    unsafe { give(token, new, 0) }
}
unsafe extern "system" fn added(this: This, object: usize, token: *mut i64) -> u32 {
    // SAFETY: contrato da função.
    unsafe { subscribe(this, object, true, token) }
}
unsafe extern "system" fn removed(this: This, object: usize, token: *mut i64) -> u32 {
    // SAFETY: idem.
    unsafe { subscribe(this, object, false, token) }
}
unsafe extern "system" fn unsubscribe(_: This, token: i64) -> u32 {
    let old = WATCH.with(|w| {
        let i = w.handlers.iter().position(|h| h.token == token)?;
        Some(w.handlers.remove(i).object)
    });
    if let Some(object) = old {
        // SAFETY: a contagem é a que `subscribe` somou.
        unsafe {
            let (this, table) = handler(object);
            (table.base.release)(this);
        }
    }
    0
}

/// Acompanha os controles que chegam e saem enquanto houver a quem avisar.
struct Watcher;
impl Player for Watcher {
    fn pulse(&self) -> bool {
        let now = present();
        let (calls, more) = WATCH.with(|w| {
            let old = core::mem::replace(&mut w.seen, now);
            let mut calls = Vec::new();
            for h in &w.handlers {
                let news = if h.arrivals { now & !old } else { old & !now };
                for i in (0..PADS).filter(|i| news >> i & 1 != 0) {
                    // SAFETY: ainda está na lista, então ainda é nosso. A contagem a mais o
                    // mantém até o aviso terminar.
                    unsafe {
                        let (this, table) = handler(h.object);
                        (table.base.add)(this);
                    }
                    calls.push((h.object, interface(i, h.kind)));
                }
            }
            (calls, !w.handlers.is_empty())
        });
        for (object, controller) in calls {
            // SAFETY: contado acima; o aviso é dado fora da trava.
            unsafe {
                let (this, table) = handler(object);
                (table.invoke)(this, 0, controller);
                (table.base.release)(this);
            }
        }
        more
    }
}

/// Entrega a classe pedida, se for uma das duas que existem.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RoGetActivationFactory(class: usize, id: Id, out: *mut usize) -> u32 {
    if out.is_null() || id.is_null() {
        return POINTER;
    }
    let name = class as *const Text;
    // SAFETY: contrato da função: `class` é um texto do Windows Runtime, que termina em zero.
    unsafe {
        out.write(0);
        let name = if name.is_null() { &[] } else { wstr((*name).data) };
        let is = |s: &str| name.iter().copied().eq(s.encode_utf16());
        let object = match () {
            () if is("Windows.Gaming.Input.Gamepad") => from_ref(&CLASSES[PAD_LIST]),
            () if is("Windows.Gaming.Input.RawGameController") => from_ref(&CLASSES[RAW_LIST]),
            () => null(),
        };
        if object.is_null() { CLASS_NOT_REGISTERED } else { query_class(object.cast(), id, out) }
    }
}
