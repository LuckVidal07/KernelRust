//! Som como no Windows moderno (WASAPI): a lista de aparelhos e o `IAudioClient`.
//!
//! Há no máximo um aparelho, a saída padrão do computador. Só existe o modo compartilhado,
//! e gravar não é possível. Os objetos sem estado são fixos; [`Com`] conta os outros.

use crate::com::{
    INVALID_ARGUMENT, Id, NO_INTERFACE, NOT_FOUND, Object, POINTER, This, Unknown, count, give, guid, query,
};
use crate::sound::{self, Locked, Player, Queue, follow};
use crate::{CoTaskMemAlloc, com};
use alloc::boxed::Box;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use apoio::wstr;
use core::ptr::{from_ref, null_mut};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use ondas::{Converter, Format, Frame, Kind};

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SetEvent(h: u64) -> i32;
    fn QueryPerformanceCounter(out: *mut u64) -> i32;
    fn GetCurrentProcessId() -> u32;
}

/// Nome da saída de som, que os programas mostram nas configurações.
pub const NAME: &str = "Alto-falantes";
const DEVICE: &str = "{0.0.0.00000000}.{f05a0fab-0001-4000-8000-000000000001}";
const DEVICE_GUID: &str = "{F05A0FAB-0001-4000-8000-000000000001}";

const MIX: Format = Format { kind: Kind::F32, channels: 2, rate: ondas::RATE };
/// 10 ms, em unidades de 100 ns.
const PERIOD: i64 = 100_000;
/// Menor espaço de um cliente: três períodos.
const SMALLEST: i64 = 3 * PERIOD;
const LARGEST: i64 = 10_000_000;

const FALSE: u32 = 1; // S_FALSE
const NOT_IMPLEMENTED: u32 = 0x8000_4001;
const OUT_OF_MEMORY: u32 = 0x8007_000e;
const NOT_INITIALIZED: u32 = 0x8889_0001;
const ALREADY_INITIALIZED: u32 = 0x8889_0002;
const WRONG_ENDPOINT: u32 = 0x8889_0003;
const DEVICE_INVALIDATED: u32 = 0x8889_0004;
const NOT_STOPPED: u32 = 0x8889_0005;
const TOO_LARGE: u32 = 0x8889_0006;
const OUT_OF_ORDER: u32 = 0x8889_0007;
const UNSUPPORTED_FORMAT: u32 = 0x8889_0008;
const INVALID_SIZE: u32 = 0x8889_0009;
const NOT_EXCLUSIVE: u32 = 0x8889_000e;
const NO_EVENTS: u32 = 0x8889_0011;
const NO_EVENT: u32 = 0x8889_0014;

const DEVICE_ID: [u8; 16] = guid(0xd666063f_1587_4e43_81f1_b948e807363f);
const ENDPOINT: [u8; 16] = guid(0x1be09788_6894_4089_8586_9a2a6c265ac5);
const COLLECTION: [u8; 16] = guid(0x0bd7a1be_7a1a_44db_8397_cc5392387b5e);
const PROPERTIES: [u8; 16] = guid(0x886d8eeb_8cf2_4446_8d02_cdba1dbdcf99);
const CLIENT: [u8; 16] = guid(0x1cb9ad4c_dbfa_4c32_b178_c2f568a703b2);
const CLIENT_2: [u8; 16] = guid(0x726778cd_f60a_4eda_82de_e47610cd78aa);
const CLIENT_3: [u8; 16] = guid(0x7ed4ee07_8e67_4cd4_8c1a_2b7a5987ad42);
const RENDER: [u8; 16] = guid(0xf294acfc_3146_4483_a7bf_addca7c260e2);
const CLOCK: [u8; 16] = guid(0xcd63314f_3fba_4a1b_812c_ef96358728e7);
const CLOCK_2: [u8; 16] = guid(0x6f49ff73_6727_49ac_a008_d98cf5e70048);
const SIMPLE_VOLUME: [u8; 16] = guid(0x87ce5498_68d6_44e5_9215_6da47ef883d8);
const STREAM_VOLUME: [u8; 16] = guid(0x93014887_242d_4068_8a15_cf5e93b90fe3);
const CHANNEL_VOLUME: [u8; 16] = guid(0x1c158861_b533_4b30_b1cf_e853e51c59b8);
const SESSION: [u8; 16] = guid(0xf4b1a599_7266_4319_a8ca_e70acb11e8cd);
const SESSION_2: [u8; 16] = guid(0xbfb7ff88_7239_4fc9_8fa2_07c950be9c6d);
const MANAGER: [u8; 16] = guid(0xbfa971f1_4d5e_40bb_935e_967039bfbee4);
const MANAGER_2: [u8; 16] = guid(0x77aa99a0_1bd6_484f_8bc7_2c654c9a9b6f);

/// Um texto que o programa libera com `CoTaskMemFree`. Nulo sem memória.
fn text(s: &str) -> *mut u16 {
    let n = s.encode_utf16().count() + 1;
    let p = CoTaskMemAlloc(2 * n).cast::<u16>();
    if !p.is_null() {
        // SAFETY: há lugar para o texto e o zero final.
        s.encode_utf16().chain([0]).enumerate().for_each(|(i, c)| unsafe { p.add(i).write(c) });
    }
    p
}
/// Um formato que o programa libera com `CoTaskMemFree`.
///
/// # Safety
/// `out` é nulo ou o lugar de um ponteiro.
unsafe fn give_format(out: *mut *mut u8, code: u32) -> u32 {
    if out.is_null() {
        return POINTER;
    }
    let p = CoTaskMemAlloc(Format::LARGEST);
    if p.is_null() {
        return OUT_OF_MEMORY;
    }
    // SAFETY: há lugar para o formato; `out` é garantido por quem chama.
    unsafe {
        p.copy_from_nonoverlapping(MIX.write().as_ptr(), Format::LARGEST);
        out.write(p);
    }
    code
}

/// A `QueryInterface` de um objeto fixo.
macro_rules! fixed_query {
    ($name:ident: $($id:expr => $object:expr),*) => {
        unsafe extern "system" fn $name(_: This, id: Id, out: *mut usize) -> u32 {
            if id.is_null() {
                return POINTER;
            }
            // SAFETY: contrato de `QueryInterface`.
            unsafe {
                $(if *id == $id {
                    return give(out, from_ref(&$object).addr(), 0);
                })*
                query(this_or(&[$(from_ref(&$object).addr()),*]), &com::UNKNOWN, id, out)
            }
        }
    };
}
/// A identidade de um objeto é a primeira interface dele.
fn this_or(all: &[usize]) -> usize {
    all[0]
}

// ---- lista de aparelhos ----

#[repr(C)]
struct Enumerator {
    base: Unknown,
    list: unsafe extern "system" fn(This, u32, u32, *mut usize) -> u32,
    default: unsafe extern "system" fn(This, u32, u32, *mut usize) -> u32,
    device: unsafe extern "system" fn(This, *const u16, *mut usize) -> u32,
    register: extern "system" fn(This, usize) -> u32,
    unregister: extern "system" fn(This, usize) -> u32,
}
static THE_ENUMERATOR: Object<Enumerator> = Object(&Enumerator {
    base: Unknown { query: query_enumerator, add: count, release: count },
    list,
    default,
    device,
    register,
    unregister: register,
});
pub fn enumerator() -> usize {
    from_ref(&THE_ENUMERATOR).addr()
}
const ENUMERATOR: [u8; 16] = guid(0xa95664d2_9614_4f35_a746_de8db63617e6);
fixed_query!(query_enumerator: ENUMERATOR => THE_ENUMERATOR);

const CAPTURE: u32 = 1;
const ACTIVE: u32 = 1;

unsafe extern "system" fn list(_: This, flow: u32, states: u32, out: *mut usize) -> u32 {
    let full = flow != CAPTURE && states & ACTIVE != 0 && sound::present();
    let list = if full { &FULL } else { &EMPTY };
    // SAFETY: contrato de `EnumAudioEndpoints`.
    unsafe { give(out, from_ref(list).addr(), 0) }
}
unsafe extern "system" fn default(_: This, flow: u32, _role: u32, out: *mut usize) -> u32 {
    let found = flow != CAPTURE && sound::present();
    let (device, code) = if found { (from_ref(&THE_DEVICE).addr(), 0) } else { (0, NOT_FOUND) };
    // SAFETY: contrato de `GetDefaultAudioEndpoint`.
    unsafe { give(out, device, code) }
}
unsafe extern "system" fn device(_: This, id: *const u16, out: *mut usize) -> u32 {
    // SAFETY: contrato de `GetDevice`.
    unsafe {
        let same = !id.is_null() && wstr(id).iter().copied().eq(DEVICE.encode_utf16());
        if same && sound::present() {
            return give(out, from_ref(&THE_DEVICE).addr(), 0);
        }
        give(out, 0, NOT_FOUND)
    }
}
/// Quem pede para ser avisado de mudanças nunca é chamado: não há o que mudar.
extern "system" fn register(_: This, client: usize) -> u32 {
    if client == 0 { POINTER } else { 0 }
}

#[repr(C)]
struct Collection {
    base: Unknown,
    count: unsafe extern "system" fn(This, *mut u32) -> u32,
    item: unsafe extern "system" fn(This, u32, *mut usize) -> u32,
}
static EMPTY: Object<Collection> = Object(&Collection {
    base: Unknown { query: query_empty, add: count, release: count },
    count: count_none,
    item: no_item,
});
static FULL: Object<Collection> =
    Object(&Collection { base: Unknown { query: query_full, add: count, release: count }, count: count_one, item });
fixed_query!(query_empty: COLLECTION => EMPTY);
fixed_query!(query_full: COLLECTION => FULL);
unsafe extern "system" fn count_none(_: This, out: *mut u32) -> u32 {
    // SAFETY: contrato de `GetCount`.
    unsafe { give(out, 0, 0) }
}
unsafe extern "system" fn count_one(_: This, out: *mut u32) -> u32 {
    // SAFETY: idem.
    unsafe { give(out, 1, 0) }
}
unsafe extern "system" fn no_item(_: This, _: u32, out: *mut usize) -> u32 {
    // SAFETY: contrato de `Item`.
    unsafe { give(out, 0, INVALID_ARGUMENT) }
}
unsafe extern "system" fn item(this: This, i: u32, out: *mut usize) -> u32 {
    if i != 0 {
        // SAFETY: idem.
        return unsafe { no_item(this, i, out) };
    }
    // SAFETY: idem.
    unsafe { give(out, from_ref(&THE_DEVICE).addr(), 0) }
}

// ---- o aparelho ----

#[repr(C)]
struct Device {
    base: Unknown,
    activate: unsafe extern "system" fn(This, Id, u32, usize, *mut usize) -> u32,
    properties: unsafe extern "system" fn(This, u32, *mut usize) -> u32,
    id: unsafe extern "system" fn(This, *mut *mut u16) -> u32,
    state: unsafe extern "system" fn(This, *mut u32) -> u32,
}
#[repr(C)]
struct Endpoint {
    base: Unknown,
    flow: unsafe extern "system" fn(This, *mut u32) -> u32,
}
static THE_DEVICE: Object<Device> = Object(&Device {
    base: Unknown { query: query_device, add: count, release: count },
    activate,
    properties,
    id: device_id,
    state: device_state,
});
static THE_ENDPOINT: Object<Endpoint> =
    Object(&Endpoint { base: Unknown { query: query_device, add: count, release: count }, flow });
fixed_query!(query_device: DEVICE_ID => THE_DEVICE, ENDPOINT => THE_ENDPOINT);

unsafe extern "system" fn activate(_: This, id: Id, _context: u32, _parameters: usize, out: *mut usize) -> u32 {
    if id.is_null() || out.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de `Activate`.
    unsafe {
        out.write(0);
        match *id {
            CLIENT | CLIENT_2 | CLIENT_3 => give(out, Com::create(Client(Locked::new(None))), 0),
            MANAGER | MANAGER_2 => give(out, from_ref(&THE_MANAGER).addr(), 0),
            _ => NO_INTERFACE,
        }
    }
}
unsafe extern "system" fn properties(_: This, _access: u32, out: *mut usize) -> u32 {
    // SAFETY: contrato de `OpenPropertyStore`.
    unsafe { give(out, from_ref(&THE_PROPERTIES).addr(), 0) }
}
unsafe extern "system" fn device_id(_: This, out: *mut *mut u16) -> u32 {
    // SAFETY: contrato de `GetId`.
    unsafe { give(out, text(DEVICE), 0) }
}
unsafe extern "system" fn device_state(_: This, out: *mut u32) -> u32 {
    // SAFETY: contrato de `GetState`.
    unsafe { give(out, ACTIVE, 0) }
}
unsafe extern "system" fn flow(_: This, out: *mut u32) -> u32 {
    // SAFETY: contrato de `GetDataFlow`. 0: saída.
    unsafe { give(out, 0, 0) }
}

type Key = *const ([u8; 16], u32);
type Variant = [u64; 3];

#[repr(C)]
struct Properties {
    base: Unknown,
    count: unsafe extern "system" fn(This, *mut u32) -> u32,
    at: unsafe extern "system" fn(This, u32, *mut ([u8; 16], u32)) -> u32,
    get: unsafe extern "system" fn(This, Key, *mut Variant) -> u32,
    set: extern "system" fn(This, Key, *const Variant) -> u32,
    commit: extern "system" fn(This) -> u32,
}
static THE_PROPERTIES: Object<Properties> = Object(&Properties {
    base: Unknown { query: query_properties, add: count, release: count },
    count: property_count,
    at: property_at,
    get: property,
    set: set_property,
    commit: count_zero,
});
fixed_query!(query_properties: PROPERTIES => THE_PROPERTIES);

const KEYS: [([u8; 16], u32); 6] = [
    (guid(0xa45c254e_df1c_4efd_8020_67d146a850e0), 14), // PKEY_Device_FriendlyName
    (guid(0xa45c254e_df1c_4efd_8020_67d146a850e0), 2),  // PKEY_Device_DeviceDesc
    (guid(0x026e516e_b814_414b_83cd_856d6fef4822), 2),  // PKEY_DeviceInterface_FriendlyName
    (guid(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e), 4),  // PKEY_AudioEndpoint_GUID
    (guid(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e), 0),  // PKEY_AudioEndpoint_FormFactor
    (guid(0xf19f064d_082c_4e27_bc73_6882a1bb8e4c), 0),  // PKEY_AudioEngine_DeviceFormat
];
unsafe extern "system" fn property_count(_: This, out: *mut u32) -> u32 {
    // SAFETY: contrato de `GetCount`.
    unsafe { give(out, KEYS.len() as u32, 0) }
}
unsafe extern "system" fn property_at(_: This, i: u32, out: *mut ([u8; 16], u32)) -> u32 {
    match KEYS.get(i as usize) {
        // SAFETY: contrato de `GetAt`.
        Some(k) => unsafe { give(out, *k, 0) },
        None => INVALID_ARGUMENT,
    }
}
unsafe extern "system" fn property(_: This, key: Key, out: *mut Variant) -> u32 {
    const NUMBER: u64 = 19;
    const TEXT: u64 = 31;
    const BLOB: u64 = 65;
    if key.is_null() {
        return POINTER;
    }
    let string = |s| [TEXT, text(s).addr() as u64, 0];
    // SAFETY: contrato de `GetValue`; quem recebe libera com `PropVariantClear`.
    unsafe {
        let key = key.read_unaligned();
        let value = match KEYS.iter().position(|k| *k == key) {
            Some(0..=1) => string(NAME),
            Some(2) => string("Placa de som"),
            Some(3) => string(DEVICE_GUID),
            // Alto-falantes.
            Some(4) => [NUMBER, 1, 0],
            Some(_) => {
                let mut p = null_mut();
                let code = give_format(&mut p, 0);
                if code != 0 {
                    return code;
                }
                [BLOB, Format::LARGEST as u64, p.addr() as u64]
            }
            // O que não existe fica vazio, e não é um erro.
            None => [0; 3],
        };
        give(out, value, 0)
    }
}
extern "system" fn set_property(_: This, _: Key, _: *const Variant) -> u32 {
    0x8003_0005 // STG_E_ACCESSDENIED
}
extern "system" fn count_zero(_: This) -> u32 {
    0
}

// ---- objetos contados ----

/// Um objeto COM com estado, liberado quando ninguém mais o usa.
#[repr(C)]
struct Com<T: Interface> {
    table: &'static T::Table,
    uses: AtomicU32,
    data: T,
}
trait Interface: Sized + 'static {
    type Table: 'static;
    const TABLE: &'static Self::Table;
    const IDS: &'static [[u8; 16]];
    /// Outra interface do mesmo objeto.
    fn other(&self, _id: &[u8; 16]) -> Option<usize> {
        None
    }
}
impl<T: Interface> Com<T> {
    const BASE: Unknown = Unknown { query: Self::query, add: Self::add, release: Self::release };

    fn create(data: T) -> usize {
        Box::into_raw(Box::new(Self { table: T::TABLE, uses: AtomicU32::new(1), data })).addr()
    }
    /// # Safety
    /// `this` é um objeto feito por `create`, ainda em uso.
    unsafe fn of<'a>(this: This) -> &'a Self {
        // SAFETY: garantido por quem chama; o endereço foi exposto na criação.
        unsafe { &*core::ptr::with_exposed_provenance(this.addr()) }
    }
    unsafe extern "system" fn query(this: This, id: Id, out: *mut usize) -> u32 {
        if out.is_null() || id.is_null() {
            return POINTER;
        }
        // SAFETY: contrato de `QueryInterface`.
        unsafe {
            let (me, id) = (Self::of(this), &*id);
            let known = *id == com::UNKNOWN || T::IDS.contains(id);
            let found = if known {
                me.uses.fetch_add(1, Ordering::Relaxed);
                Some(this.addr())
            } else {
                me.data.other(id)
            };
            give(out, found.unwrap_or(0), if found.is_some() { 0 } else { NO_INTERFACE })
        }
    }
    extern "system" fn add(this: This) -> u32 {
        // SAFETY: contrato de `AddRef`.
        unsafe { Self::of(this) }.uses.fetch_add(1, Ordering::Relaxed) + 1
    }
    extern "system" fn release(this: This) -> u32 {
        // SAFETY: contrato de `Release`.
        let left = unsafe { Self::of(this) }.uses.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // SAFETY: era o último uso, e `create` fez o objeto com `Box`.
            drop(unsafe { Box::from_raw(core::ptr::with_exposed_provenance_mut::<Self>(this.addr())) });
        }
        left
    }
}
/// # Safety
/// Como em `Com::of`.
unsafe fn data<'a, T: Interface>(this: This) -> &'a T {
    // SAFETY: garantido por quem chama.
    unsafe { &Com::<T>::of(this).data }
}

// ---- o som de um cliente ----

struct Lent {
    converter: Converter,
    /// Onde o programa escreve, e quantas amostras pediu. Zero se não pediu.
    buffer: Vec<u8>,
    count: u32,
    converted: Vec<Frame>,
    /// O que já tinha tocado no último `Reset`, e o que o programa entregou desde então.
    start: u64,
    received: u64,
}
struct Stream {
    queue: Queue,
    format: Format,
    /// Espaço, em amostras do programa.
    size: u32,
    by_event: bool,
    event: AtomicU64,
    active: AtomicBool,
    channels: [AtomicU32; 2],
    lent: Locked<Lent>,
}

/// Volume do programa inteiro, que `ISimpleAudioVolume` muda.
static VOLUME: AtomicU32 = AtomicU32::new(1f32.to_bits());
static MUTED: AtomicBool = AtomicBool::new(false);
static STREAMS: Locked<Vec<Weak<Stream>>> = Locked::new(Vec::new());

impl Stream {
    fn new(format: Format, duration: i64, by_event: bool) -> Result<Arc<Self>, u32> {
        let duration = duration.clamp(SMALLEST, LARGEST) as u64;
        let size = (duration * u64::from(format.rate)).div_ceil(LARGEST as u64) as u32;
        let converter = Converter::new(format);
        // As sobras de cada conversão podem somar um pouco mais.
        let Some(queue) = Queue::open(converter.most(size as usize) + 64) else { return Err(DEVICE_INVALIDATED) };
        let lent = Lent { converter, buffer: Vec::new(), count: 0, converted: Vec::new(), start: 0, received: 0 };
        let s = Arc::new(Self {
            queue,
            format,
            size,
            by_event,
            event: AtomicU64::new(0),
            active: AtomicBool::new(false),
            channels: [const { AtomicU32::new(1f32.to_bits()) }; 2],
            lent: Locked::new(lent),
        });
        s.apply_volume();
        STREAMS.with(|all| {
            all.retain(|s| s.strong_count() > 0);
            all.push(Arc::downgrade(&s));
        });
        Ok(s)
    }

    fn padding(&self) -> u32 {
        let [waiting, _] = self.queue.state();
        let count = self.lent.with(|l| l.converter.back(waiting));
        (count as u32).max((waiting > 0).into()).min(self.size)
    }

    /// Amostras do programa já tocadas.
    fn played(&self) -> u64 {
        let [_, played] = self.queue.state();
        self.lent.with(|l| {
            // As últimas amostras ficam no conversor, à espera das próximas.
            // SAFETY: a trava está presa.
            if unsafe { self.queue.finished(played) } {
                l.received
            } else {
                l.converter.back(played.saturating_sub(l.start))
            }
        })
    }

    fn apply_volume(&self) {
        let all = if MUTED.load(Ordering::Relaxed) { 0.0 } else { f32::from_bits(VOLUME.load(Ordering::Relaxed)) };
        self.queue.volume([0, 1].map(|c: usize| all * f32::from_bits(self.channels[c].load(Ordering::Relaxed))));
    }
}

impl Player for Stream {
    /// O aviso de que há lugar para mais, a cada período.
    fn pulse(&self) -> bool {
        if !self.active.load(Ordering::Acquire) {
            return false;
        }
        // SAFETY: chamada simples; um evento já fechado é recusado.
        unsafe { SetEvent(self.event.load(Ordering::Acquire)) };
        true
    }
}

// ---- IAudioClient ----

struct Client(Locked<Option<Arc<Stream>>>);
impl Drop for Client {
    fn drop(&mut self) {
        // Os outros objetos deste som podem continuar em uso.
        if let Some(s) = self.0.with(|s| s.take()) {
            s.active.store(false, Ordering::Release);
            s.queue.pause();
        }
    }
}
#[repr(C)]
struct ClientTable {
    base: Unknown,
    initialize: unsafe extern "system" fn(This, u32, u32, i64, i64, *const u8, usize) -> u32,
    size: unsafe extern "system" fn(This, *mut u32) -> u32,
    latency: unsafe extern "system" fn(This, *mut i64) -> u32,
    padding: unsafe extern "system" fn(This, *mut u32) -> u32,
    supported: unsafe extern "system" fn(This, u32, *const u8, *mut *mut u8) -> u32,
    mix: unsafe extern "system" fn(This, *mut *mut u8) -> u32,
    period: unsafe extern "system" fn(This, *mut i64, *mut i64) -> u32,
    start: unsafe extern "system" fn(This) -> u32,
    stop: unsafe extern "system" fn(This) -> u32,
    reset: unsafe extern "system" fn(This) -> u32,
    set_event: unsafe extern "system" fn(This, u64) -> u32,
    service: unsafe extern "system" fn(This, Id, *mut usize) -> u32,
    // IAudioClient2
    offload: unsafe extern "system" fn(This, u32, *mut i32) -> u32,
    set_properties: extern "system" fn(This, usize) -> u32,
    size_limits: extern "system" fn(This, usize, i32, usize, usize) -> u32,
    // IAudioClient3
    periods: unsafe extern "system" fn(This, *const u8, *mut u32, *mut u32, *mut u32, *mut u32) -> u32,
    current_period: unsafe extern "system" fn(This, *mut *mut u8, *mut u32) -> u32,
    initialize_shared: unsafe extern "system" fn(This, u32, u32, *const u8, usize) -> u32,
}
impl Interface for Client {
    type Table = ClientTable;
    const TABLE: &'static ClientTable = &ClientTable {
        base: Com::<Self>::BASE,
        initialize,
        size,
        latency,
        padding,
        supported,
        mix,
        period,
        start,
        stop,
        reset,
        set_event,
        service,
        offload,
        set_properties,
        size_limits,
        periods,
        current_period,
        initialize_shared,
    };
    const IDS: &'static [[u8; 16]] = &[CLIENT, CLIENT_2, CLIENT_3];
}

/// O som já preparado de um cliente.
///
/// # Safety
/// `this` é um `IAudioClient`.
unsafe fn stream(this: This) -> Result<Arc<Stream>, u32> {
    // SAFETY: garantido por quem chama.
    unsafe { data::<Client>(this) }.0.with(|s| s.clone()).ok_or(NOT_INITIALIZED)
}
/// Desiste da função com o código do erro.
macro_rules! check {
    ($r:expr) => {
        match $r {
            Ok(v) => v,
            Err(code) => return code,
        }
    };
}

unsafe extern "system" fn initialize(
    this: This,
    mode: u32,
    flags: u32,
    duration: i64,
    _period: i64,
    format: *const u8,
    _session: usize,
) -> u32 {
    const EXCLUSIVE: u32 = 1;
    const LOOPBACK: u32 = 0x2_0000;
    const BY_EVENT: u32 = 0x4_0000;
    if format.is_null() {
        return POINTER;
    }
    if mode == EXCLUSIVE {
        return NOT_EXCLUSIVE;
    }
    if flags & LOOPBACK != 0 {
        return WRONG_ENDPOINT;
    }
    // SAFETY: contrato de `Initialize`.
    unsafe {
        let Some(format) = sound::format(format) else { return UNSUPPORTED_FORMAT };
        data::<Client>(this).0.with(|s| {
            if s.is_some() {
                return ALREADY_INITIALIZED;
            }
            *s = Some(check!(Stream::new(format, duration, flags & BY_EVENT != 0)));
            0
        })
    }
}
unsafe extern "system" fn size(this: This, out: *mut u32) -> u32 {
    // SAFETY: contrato de `GetBufferSize`.
    unsafe { give(out, check!(stream(this)).size, 0) }
}
unsafe extern "system" fn latency(this: This, out: *mut i64) -> u32 {
    // SAFETY: contrato de `GetStreamLatency`. É quanto o kernel deixa pronto à frente.
    unsafe {
        check!(stream(this));
        give(out, 4 * PERIOD, 0)
    }
}
unsafe extern "system" fn padding(this: This, out: *mut u32) -> u32 {
    // SAFETY: contrato de `GetCurrentPadding`.
    unsafe { give(out, check!(stream(this)).padding(), 0) }
}
unsafe extern "system" fn supported(_: This, mode: u32, format: *const u8, closest: *mut *mut u8) -> u32 {
    if format.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de `IsFormatSupported`.
    unsafe {
        if !closest.is_null() {
            closest.write(null_mut());
        }
        match sound::format(format) {
            _ if mode != 0 => UNSUPPORTED_FORMAT,
            Some(_) => 0,
            None if closest.is_null() => UNSUPPORTED_FORMAT,
            None => give_format(closest, FALSE),
        }
    }
}
unsafe extern "system" fn mix(_: This, out: *mut *mut u8) -> u32 {
    // SAFETY: contrato de `GetMixFormat`.
    unsafe { give_format(out, 0) }
}
unsafe extern "system" fn period(_: This, default: *mut i64, smallest: *mut i64) -> u32 {
    if default.is_null() && smallest.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de `GetDevicePeriod`: um dos dois pode ser nulo.
    unsafe {
        give(default, PERIOD, 0);
        give(smallest, PERIOD, 0);
    }
    0
}
unsafe extern "system" fn start(this: This) -> u32 {
    // SAFETY: contrato de `Start`.
    let s = check!(unsafe { stream(this) });
    if s.by_event && s.event.load(Ordering::Acquire) == 0 {
        return NO_EVENT;
    }
    if s.active.swap(true, Ordering::AcqRel) {
        return NOT_STOPPED;
    }
    s.queue.play();
    if s.by_event {
        follow(s);
    }
    0
}
unsafe extern "system" fn stop(this: This) -> u32 {
    // SAFETY: contrato de `Stop`.
    let s = check!(unsafe { stream(this) });
    s.queue.pause();
    if s.active.swap(false, Ordering::AcqRel) { 0 } else { FALSE }
}
unsafe extern "system" fn reset(this: This) -> u32 {
    // SAFETY: contrato de `Reset`.
    let s = check!(unsafe { stream(this) });
    if s.active.load(Ordering::Acquire) {
        return NOT_STOPPED;
    }
    s.lent.with(|l| {
        if l.count != 0 {
            return 0x8889_000b; // AUDCLNT_E_BUFFER_OPERATION_PENDING
        }
        l.converter.reset();
        // SAFETY: a fila só muda com esta trava.
        l.start = unsafe { s.queue.clear() };
        l.received = 0;
        0
    })
}
unsafe extern "system" fn set_event(this: This, event: u64) -> u32 {
    if event == 0 {
        return INVALID_ARGUMENT;
    }
    // SAFETY: contrato de `SetEventHandle`.
    let s = check!(unsafe { stream(this) });
    if !s.by_event {
        return NO_EVENTS;
    }
    s.event.store(event, Ordering::Release);
    0
}
unsafe extern "system" fn service(this: This, id: Id, out: *mut usize) -> u32 {
    if id.is_null() || out.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de `GetService`.
    unsafe {
        out.write(0);
        let s = check!(stream(this));
        let object = match *id {
            RENDER => Com::create(Render(s)),
            CLOCK => Com::create(Clock(s)),
            CLOCK_2 => Com::create(Clock2(s)),
            STREAM_VOLUME => Com::create(StreamVolume(s)),
            CHANNEL_VOLUME => Com::create(ChannelVolume(s)),
            SIMPLE_VOLUME => from_ref(&THE_VOLUME).addr(),
            SESSION | SESSION_2 => from_ref(&THE_SESSION).addr(),
            _ => return NO_INTERFACE,
        };
        give(out, object, 0)
    }
}
unsafe extern "system" fn offload(_: This, _category: u32, out: *mut i32) -> u32 {
    // SAFETY: contrato de `IsOffloadCapable`.
    unsafe { give(out, 0, 0) }
}
extern "system" fn set_properties(_: This, p: usize) -> u32 {
    if p == 0 { POINTER } else { 0 }
}
extern "system" fn size_limits(_: This, _: usize, _: i32, _: usize, _: usize) -> u32 {
    0x8889_0022 // AUDCLNT_E_OFFLOAD_MODE_ONLY
}
unsafe extern "system" fn periods(
    _: This,
    format: *const u8,
    default: *mut u32,
    unit: *mut u32,
    smallest: *mut u32,
    largest: *mut u32,
) -> u32 {
    // SAFETY: contrato de `GetSharedModeEnginePeriod`.
    unsafe {
        let Some(f) = sound::format(format) else { return UNSUPPORTED_FORMAT };
        [default, unit, smallest, largest].into_iter().fold(0, |bad, p| bad | give(p, f.rate / 100, 0))
    }
}
unsafe extern "system" fn current_period(_: This, format: *mut *mut u8, frames: *mut u32) -> u32 {
    // SAFETY: contrato de `GetCurrentSharedModeEnginePeriod`.
    unsafe {
        let code = give(frames, MIX.rate / 100, 0);
        if code != 0 { code } else { give_format(format, 0) }
    }
}
unsafe extern "system" fn initialize_shared(this: This, flags: u32, _: u32, format: *const u8, session: usize) -> u32 {
    // SAFETY: contrato de `InitializeSharedAudioStream`.
    unsafe { initialize(this, 0, flags, SMALLEST, 0, format, session) }
}

// ---- serviços de um cliente ----

struct Render(Arc<Stream>);
#[repr(C)]
struct RenderTable {
    base: Unknown,
    get: unsafe extern "system" fn(This, u32, *mut *mut u8) -> u32,
    release: unsafe extern "system" fn(This, u32, u32) -> u32,
}
impl Interface for Render {
    type Table = RenderTable;
    const TABLE: &'static RenderTable =
        &RenderTable { base: Com::<Self>::BASE, get: get_buffer, release: release_buffer };
    const IDS: &'static [[u8; 16]] = &[RENDER];
}
unsafe extern "system" fn get_buffer(this: This, count: u32, out: *mut *mut u8) -> u32 {
    // SAFETY: contrato de `GetBuffer`.
    let s = unsafe { &data::<Render>(this).0 };
    let free = s.size - s.padding();
    s.lent.with(|l| {
        let (code, p) = if l.count != 0 {
            (OUT_OF_ORDER, null_mut())
        } else if count > free {
            (TOO_LARGE, null_mut())
        } else if count == 0 {
            (0, null_mut())
        } else {
            l.count = count;
            l.buffer.resize(count as usize * s.format.frame(), 0);
            (0, l.buffer.as_mut_ptr())
        };
        // SAFETY: idem. O programa só usa a área até `ReleaseBuffer`, e ela não muda até lá.
        unsafe { give(out, p, code) }
    })
}
unsafe extern "system" fn release_buffer(this: This, count: u32, flags: u32) -> u32 {
    const SILENT: u32 = 2;
    // SAFETY: contrato de `ReleaseBuffer`.
    let s = unsafe { &data::<Render>(this).0 };
    s.lent.with(|l| {
        if count > l.count {
            return if l.count == 0 { OUT_OF_ORDER } else { INVALID_SIZE };
        }
        l.count = 0;
        let used = &mut l.buffer[..count as usize * s.format.frame()];
        if flags & SILENT != 0 {
            used.fill(s.format.silence());
        }
        l.received += u64::from(count);
        l.converted.clear();
        l.converter.convert(used, &mut l.converted);
        // SAFETY: a fila só muda com esta trava. Cabe tudo: `get_buffer` conferiu.
        unsafe { s.queue.write(&l.converted) };
        0
    })
}

fn now() -> u64 {
    let mut t = 0;
    // SAFETY: variável local. O contador do Fusao já anda em unidades de 100 ns.
    unsafe { QueryPerformanceCounter(&mut t) };
    t
}
struct Clock(Arc<Stream>);
struct Clock2(Arc<Stream>);
#[repr(C)]
struct ClockTable {
    base: Unknown,
    frequency: unsafe extern "system" fn(This, *mut u64) -> u32,
    position: unsafe extern "system" fn(This, *mut u64, *mut u64) -> u32,
    characteristics: unsafe extern "system" fn(This, *mut u32) -> u32,
}
#[repr(C)]
struct Clock2Table {
    base: Unknown,
    position: unsafe extern "system" fn(This, *mut u64, *mut u64) -> u32,
}
impl Interface for Clock {
    type Table = ClockTable;
    const TABLE: &'static ClockTable =
        &ClockTable { base: Com::<Self>::BASE, frequency, position: position::<Self>, characteristics };
    const IDS: &'static [[u8; 16]] = &[CLOCK];
    fn other(&self, id: &[u8; 16]) -> Option<usize> {
        (*id == CLOCK_2).then(|| Com::create(Clock2(self.0.clone())))
    }
}
impl Interface for Clock2 {
    type Table = Clock2Table;
    const TABLE: &'static Clock2Table = &Clock2Table { base: Com::<Self>::BASE, position: position::<Self> };
    const IDS: &'static [[u8; 16]] = &[CLOCK_2];
    fn other(&self, id: &[u8; 16]) -> Option<usize> {
        (*id == CLOCK).then(|| Com::create(Clock(self.0.clone())))
    }
}
/// Objetos de um som.
trait OfStream: Interface {
    fn stream(&self) -> &Stream;
}
macro_rules! of_stream {
    ($($t:ident)*) => {$(impl OfStream for $t {
        fn stream(&self) -> &Stream {
            &self.0
        }
    })*};
}
of_stream!(Clock Clock2 StreamVolume ChannelVolume);

/// Conta em amostras do programa.
unsafe extern "system" fn frequency(this: This, out: *mut u64) -> u32 {
    // SAFETY: contrato de `GetFrequency`.
    unsafe { give(out, data::<Clock>(this).0.format.rate.into(), 0) }
}
unsafe extern "system" fn position<T: OfStream>(this: This, out: *mut u64, when: *mut u64) -> u32 {
    // SAFETY: contrato de `GetPosition` e `GetDevicePosition`: `when` pode ser nulo.
    unsafe {
        let played = data::<T>(this).stream().played();
        give(when, now(), 0);
        give(out, played, 0)
    }
}
unsafe extern "system" fn characteristics(_: This, out: *mut u32) -> u32 {
    // SAFETY: contrato de `GetCharacteristics`.
    unsafe { give(out, 1, 0) }
}

/// Volume de cada canal. A segunda interface recebe também quem fez a mudança.
struct StreamVolume(Arc<Stream>);
struct ChannelVolume(Arc<Stream>);
#[repr(C)]
struct VolumesTable {
    base: Unknown,
    channels: unsafe extern "system" fn(This, *mut u32) -> u32,
    set: unsafe extern "system" fn(This, u32, f32, usize) -> u32,
    get: unsafe extern "system" fn(This, u32, *mut f32) -> u32,
    set_all: unsafe extern "system" fn(This, u32, *const f32, usize) -> u32,
    get_all: unsafe extern "system" fn(This, u32, *mut f32) -> u32,
}
const fn volumes_table<T: OfStream>() -> VolumesTable {
    // O argumento a mais fica em um registrador, que a outra interface só não usa.
    VolumesTable {
        base: Com::<T>::BASE,
        channels: channels::<T>,
        set: set_channel::<T>,
        get: get_channel::<T>,
        set_all: set_channels::<T>,
        get_all: get_channels::<T>,
    }
}
impl Interface for StreamVolume {
    type Table = VolumesTable;
    const TABLE: &'static VolumesTable = &volumes_table::<Self>();
    const IDS: &'static [[u8; 16]] = &[STREAM_VOLUME];
}
impl Interface for ChannelVolume {
    type Table = VolumesTable;
    const TABLE: &'static VolumesTable = &volumes_table::<Self>();
    const IDS: &'static [[u8; 16]] = &[CHANNEL_VOLUME];
}
fn is_volume(v: f32) -> bool {
    (0.0..=1.0).contains(&v)
}
unsafe extern "system" fn channels<T: OfStream>(this: This, out: *mut u32) -> u32 {
    // SAFETY: contrato de `GetChannelCount`.
    unsafe { give(out, data::<T>(this).stream().format.channels.into(), 0) }
}
unsafe extern "system" fn set_channel<T: OfStream>(this: This, i: u32, v: f32, _: usize) -> u32 {
    // SAFETY: contrato de `SetChannelVolume`.
    let s = unsafe { data::<T>(this).stream() };
    if i >= s.format.channels.into() || !is_volume(v) {
        return INVALID_ARGUMENT;
    }
    if s.format.channels == 1 {
        s.channels.iter().for_each(|c| c.store(v.to_bits(), Ordering::Relaxed));
    } else if let Some(c) = s.channels.get(i as usize) {
        c.store(v.to_bits(), Ordering::Relaxed);
    }
    s.apply_volume();
    0
}
unsafe extern "system" fn get_channel<T: OfStream>(this: This, i: u32, out: *mut f32) -> u32 {
    // SAFETY: contrato de `GetChannelVolume`.
    unsafe {
        let s = data::<T>(this).stream();
        if i >= s.format.channels.into() {
            return INVALID_ARGUMENT;
        }
        // Os canais além dos dois da saída não têm volume próprio.
        let v = s.channels.get(i as usize).map_or(1.0, |c| f32::from_bits(c.load(Ordering::Relaxed)));
        give(out, v, 0)
    }
}
unsafe extern "system" fn set_channels<T: OfStream>(this: This, n: u32, v: *const f32, _: usize) -> u32 {
    // SAFETY: contrato de `SetAllVolumes`: `v` tem `n` valores.
    unsafe {
        if v.is_null() {
            return POINTER;
        }
        if n != data::<T>(this).stream().format.channels.into() {
            return INVALID_ARGUMENT;
        }
        (0..n).map(|i| set_channel::<T>(this, i, v.add(i as usize).read_unaligned(), 0)).fold(0, |a, b| a | b)
    }
}
unsafe extern "system" fn get_channels<T: OfStream>(this: This, n: u32, out: *mut f32) -> u32 {
    // SAFETY: contrato de `GetAllVolumes`: `out` tem lugar para `n` valores.
    unsafe {
        if out.is_null() {
            return POINTER;
        }
        if n != data::<T>(this).stream().format.channels.into() {
            return INVALID_ARGUMENT;
        }
        (0..n).map(|i| get_channel::<T>(this, i, out.add(i as usize))).fold(0, |a, b| a | b)
    }
}

// ---- a sessão: o programa inteiro ----

#[repr(C)]
struct VolumeTable {
    base: Unknown,
    set: extern "system" fn(This, f32, usize) -> u32,
    get: unsafe extern "system" fn(This, *mut f32) -> u32,
    set_mute: extern "system" fn(This, i32, usize) -> u32,
    get_mute: unsafe extern "system" fn(This, *mut i32) -> u32,
}
static THE_VOLUME: Object<VolumeTable> = Object(&VolumeTable {
    base: Unknown { query: query_volume, add: count, release: count },
    set: set_volume,
    get: get_volume,
    set_mute,
    get_mute,
});
fixed_query!(query_volume: SIMPLE_VOLUME => THE_VOLUME, SESSION => THE_SESSION, SESSION_2 => THE_SESSION);

fn apply_volume() {
    let all: Vec<_> = STREAMS.with(|s| s.iter().filter_map(Weak::upgrade).collect());
    all.iter().for_each(|s| s.apply_volume());
}
extern "system" fn set_volume(_: This, v: f32, _: usize) -> u32 {
    if !is_volume(v) {
        return INVALID_ARGUMENT;
    }
    VOLUME.store(v.to_bits(), Ordering::Relaxed);
    apply_volume();
    0
}
unsafe extern "system" fn get_volume(_: This, out: *mut f32) -> u32 {
    // SAFETY: contrato de `GetMasterVolume`.
    unsafe { give(out, f32::from_bits(VOLUME.load(Ordering::Relaxed)), 0) }
}
extern "system" fn set_mute(_: This, on: i32, _: usize) -> u32 {
    MUTED.store(on != 0, Ordering::Relaxed);
    apply_volume();
    0
}
unsafe extern "system" fn get_mute(_: This, out: *mut i32) -> u32 {
    // SAFETY: contrato de `GetMute`.
    unsafe { give(out, MUTED.load(Ordering::Relaxed).into(), 0) }
}

#[repr(C)]
struct SessionTable {
    base: Unknown,
    state: unsafe extern "system" fn(This, *mut u32) -> u32,
    name: unsafe extern "system" fn(This, *mut *mut u16) -> u32,
    set_name: extern "system" fn(This, usize, usize) -> u32,
    icon: unsafe extern "system" fn(This, *mut *mut u16) -> u32,
    set_icon: extern "system" fn(This, usize, usize) -> u32,
    group: unsafe extern "system" fn(This, *mut [u8; 16]) -> u32,
    set_group: extern "system" fn(This, usize, usize) -> u32,
    register: extern "system" fn(This, usize) -> u32,
    unregister: extern "system" fn(This, usize) -> u32,
    // IAudioSessionControl2
    id: unsafe extern "system" fn(This, *mut *mut u16) -> u32,
    instance: unsafe extern "system" fn(This, *mut *mut u16) -> u32,
    process: unsafe extern "system" fn(This, *mut u32) -> u32,
    system: extern "system" fn(This) -> u32,
    ducking: extern "system" fn(This, i32) -> u32,
}
static THE_SESSION: Object<SessionTable> = Object(&SessionTable {
    base: Unknown { query: query_volume_of_session, add: count, release: count },
    state: session_state,
    name: empty_text,
    set_name: accept,
    icon: empty_text,
    set_icon: accept,
    group,
    set_group: accept,
    register,
    unregister: register,
    id: session_id,
    instance: session_id,
    process,
    system: not_system,
    ducking,
});
fixed_query!(query_volume_of_session: SESSION => THE_SESSION, SESSION_2 => THE_SESSION, SIMPLE_VOLUME => THE_VOLUME);

unsafe extern "system" fn session_state(_: This, out: *mut u32) -> u32 {
    let playing = STREAMS.with(|s| s.iter().filter_map(Weak::upgrade).any(|s| s.active.load(Ordering::Relaxed)));
    // SAFETY: contrato de `GetState`.
    unsafe { give(out, playing.into(), 0) }
}
unsafe extern "system" fn empty_text(_: This, out: *mut *mut u16) -> u32 {
    // SAFETY: contrato de `GetDisplayName` e `GetIconPath`.
    unsafe { give(out, text(""), 0) }
}
unsafe extern "system" fn session_id(_: This, out: *mut *mut u16) -> u32 {
    // SAFETY: contrato de `GetSessionIdentifier`.
    unsafe { give(out, text(DEVICE), 0) }
}
extern "system" fn accept(_: This, _: usize, _: usize) -> u32 {
    0
}
unsafe extern "system" fn group(_: This, out: *mut [u8; 16]) -> u32 {
    // SAFETY: contrato de `GetGroupingParam`.
    unsafe { give(out, [0; 16], 0) }
}
unsafe extern "system" fn process(_: This, out: *mut u32) -> u32 {
    // SAFETY: contrato de `GetProcessId`.
    unsafe { give(out, GetCurrentProcessId(), 0) }
}
extern "system" fn not_system(_: This) -> u32 {
    FALSE
}
extern "system" fn ducking(_: This, _: i32) -> u32 {
    0
}

#[repr(C)]
struct ManagerTable {
    base: Unknown,
    control: unsafe extern "system" fn(This, Id, u32, *mut usize) -> u32,
    volume: unsafe extern "system" fn(This, Id, u32, *mut usize) -> u32,
    // IAudioSessionManager2
    list: unsafe extern "system" fn(This, *mut usize) -> u32,
    register: extern "system" fn(This, usize) -> u32,
    unregister: extern "system" fn(This, usize) -> u32,
    register_duck: extern "system" fn(This, usize, usize) -> u32,
    unregister_duck: extern "system" fn(This, usize) -> u32,
}
static THE_MANAGER: Object<ManagerTable> = Object(&ManagerTable {
    base: Unknown { query: query_manager, add: count, release: count },
    control,
    volume,
    list: sessions,
    register,
    unregister: register,
    register_duck: accept,
    unregister_duck: register,
});
fixed_query!(query_manager: MANAGER => THE_MANAGER, MANAGER_2 => THE_MANAGER);
unsafe extern "system" fn control(_: This, _: Id, _: u32, out: *mut usize) -> u32 {
    // SAFETY: contrato de `GetAudioSessionControl`.
    unsafe { give(out, from_ref(&THE_SESSION).addr(), 0) }
}
unsafe extern "system" fn volume(_: This, _: Id, _: u32, out: *mut usize) -> u32 {
    // SAFETY: contrato de `GetSimpleAudioVolume`.
    unsafe { give(out, from_ref(&THE_VOLUME).addr(), 0) }
}
/// Um programa não vê o som dos outros.
unsafe extern "system" fn sessions(_: This, out: *mut usize) -> u32 {
    // SAFETY: contrato de `GetSessionEnumerator`.
    unsafe { give(out, 0, NOT_IMPLEMENTED) }
}
