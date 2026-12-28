//! Peças sem dependência de hardware, compartilhadas pelo carregador e pelo
//! kernel. Por não tocarem na máquina, podem ser testadas com `cargo test`.
#![cfg_attr(not(test), no_std)]

pub mod ansi;
pub mod bootinfo;
pub mod elf;
pub mod font;
pub mod frames;
pub mod heap;
pub mod keyboard;
pub mod layout;
pub mod pad;
pub mod paging;
