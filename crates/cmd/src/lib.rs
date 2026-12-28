//! Linguagem do `cmd.exe`: separa uma linha em comandos e troca as variáveis. Segue a
//! documentação da Microsoft (`help cmd`, `help if`, `help for`, `help set`).
#![no_std]

extern crate alloc;

mod calc;
mod expand;
mod parse;

pub use calc::{Variables, calculate};
pub use expand::{delayed, loops, percent};
pub use parse::{Condition, Error, Items, Node, Redirect, Target, parse, words};
