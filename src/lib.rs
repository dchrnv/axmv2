//! Корень библиотеки. Паспорт:
//! кто: собирает модули в одну библиотеку и показывает байты человеку;
//! принимает: байты (`show`);
//! отдаёт: текст или шестнадцатеричную запись;
//! зовёт: -;
//! меняет: ничего;
//! не делает: не хранит и не считает;
//! при замене: новый модуль объявляется здесь и в `passport`.

#![doc = include_str!("../GUIDE.md")]
pub mod api;
pub mod array;
pub mod assemble;
pub mod disk;
#[cfg(not(target_arch = "wasm32"))]
pub mod focus;
#[cfg(not(target_arch = "wasm32"))]
pub mod frames;
pub mod kinds;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp;
pub mod memory;
pub mod passport;
pub mod recall;
pub mod seek_borders;
pub mod seek_frames;
pub mod seek_parts;
pub mod seek_repeats;
pub mod seek_signs;
#[cfg(not(target_arch = "wasm32"))]
pub mod sense;
#[cfg(not(target_arch = "wasm32"))]
pub mod serve;
#[cfg(not(target_arch = "wasm32"))]
pub mod sleep;
pub mod splice;
pub mod store;
pub mod terminal;
#[cfg(not(target_arch = "wasm32"))]
pub mod times;
pub use memory::{Error, Memory, Report};

/// Показать байты: текстом, а если это не текст, шестнадцатерично.
pub fn show(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) if !s.chars().any(|c| c.is_control() && !"\n\t\r\u{c}".contains(c)) => s.into(),
        _ => b.iter().map(|x| if x.is_ascii_graphic() { (*x as char).to_string() } else { format!("‹{x:02x}›") }).collect(),
    }
}
