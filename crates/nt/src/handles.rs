//! Tabela de handles de um processo.

use crate::world::World;
use abi::Common;
use abi::io::{Locked, Open, close};
use alloc::sync::Arc;
use alloc::vec::Vec;
use ntabi::status;

const MAX_HANDLES: usize = 4096;

/// O que um handle descreve. Cada cópia é desfeita por `drop_item`.
#[derive(Clone)]
pub enum Item {
    File(Arc<Open>),
    /// Objeto de `World`.
    Object(u32),
}

pub struct Slot {
    pub item: Item,
    /// Um processo novo pode recebê-lo.
    pub inherit: bool,
    /// Não pode ser fechado.
    pub protect: bool,
}

#[derive(Default)]
pub struct Table {
    slots: Vec<Option<Slot>>,
}

fn index(h: u64) -> Option<usize> {
    (h != 0 && h.is_multiple_of(4)).then(|| usize::try_from(h / 4 - 1).ok()).flatten()
}

impl Table {
    pub fn get(&mut self, h: u64) -> Result<&mut Slot, u32> {
        index(h).and_then(|i| self.slots.get_mut(i)?.as_mut()).ok_or(status::INVALID_HANDLE)
    }

    pub fn room(&self) -> Result<(), u32> {
        let full = self.slots.len() >= MAX_HANDLES && self.slots.iter().all(Option::is_some);
        if full { Err(status::TOO_MANY_OPENED_FILES) } else { Ok(()) }
    }

    /// Quem chama confere `room` antes de criar o que vai guardar.
    pub fn insert(&mut self, item: Item, inherit: bool) -> u64 {
        let i = self.slots.iter().position(Option::is_none).unwrap_or(self.slots.len());
        let h = (i as u64 + 1) * 4;
        self.place(h, item, inherit);
        h
    }

    /// Guarda em um número escolhido. `false` se ele não serve ou já está em uso.
    pub fn place(&mut self, h: u64, item: Item, inherit: bool) -> bool {
        let Some(i) = index(h).filter(|i| *i <= MAX_HANDLES) else { return false };
        while self.slots.len() <= i {
            self.slots.push(None);
        }
        let free = self.slots[i].is_none();
        if free {
            self.slots[i] = Some(Slot { item, inherit, protect: false });
        }
        free
    }

    pub fn take(&mut self, h: u64) -> Result<Item, u32> {
        if self.get(h)?.protect {
            return Err(status::INVALID_HANDLE);
        }
        index(h).and_then(|i| self.slots[i].take()).map(|s| s.item).ok_or(status::INVALID_HANDLE)
    }

    pub fn iter(&self) -> impl Iterator<Item = (u64, &Slot)> {
        self.slots.iter().enumerate().filter_map(|(i, s)| Some(((i as u64 + 1) * 4, s.as_ref()?)))
    }

    pub fn holds(&self, open: &Arc<Open>) -> bool {
        self.iter().any(|(_, s)| matches!(&s.item, Item::File(o) if Arc::ptr_eq(o, open)))
    }
}

pub fn drop_item(item: Item, world: &World, sys: &mut dyn Common) {
    match item {
        Item::File(o) => close(o, sys),
        Item::Object(id) => world.with(|w| w.closed(id, sys)),
    }
}

/// Fecha tudo o que uma tabela tem.
pub fn clear(table: &Locked<Table>, world: &World, sys: &mut dyn Common) {
    for slot in table.with(|t| core::mem::take(&mut t.slots)).into_iter().flatten() {
        drop_item(slot.item, world, sys);
    }
}
