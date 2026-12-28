//! Valores que o programa associa a um objeto. Ficam deste lado: ao hospedeiro não servem, e
//! ele não reconheceria os objetos representados aqui por ponteiros.

use crate::calls::Ids;
use crate::result;
use alloc::collections::BTreeMap;
use apoio::Global;
use apoio::lock::Section;
use venus::codec::Names;

static LOCK: Section = Section::new();
/// Por lugar, tipo de objeto e objeto.
static VALUES: Global<BTreeMap<(u64, u32, u64), u64>> = Global::new(BTreeMap::new());

fn values<R>(f: impl FnOnce(&mut BTreeMap<(u64, u32, u64), u64>) -> R) -> R {
    let _guard = LOCK.lock();
    // SAFETY: a trava está presa e nenhum `f` volta aqui.
    f(unsafe { VALUES.get() })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreatePrivateDataSlot(_: u64, _: u64, _: u64, out: *mut u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { out.write(Ids.fresh()) };
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyPrivateDataSlot(_: u64, slot: u64, _: u64) {
    values(|v| v.retain(|k, _| k.0 != slot));
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkSetPrivateData(_: u64, kind: u32, object: u64, slot: u64, value: u64) -> i32 {
    values(|v| v.insert((slot, kind, object), value));
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPrivateData(_: u64, kind: u32, object: u64, slot: u64, out: *mut u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { out.write(values(|v| v.get(&(slot, kind, object)).copied()).unwrap_or(0)) };
}
