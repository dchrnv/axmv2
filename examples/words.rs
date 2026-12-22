//! Напечатать слова куска через пробел: `words <файл> [тип]`.
use axmv2::{store::NONE, Memory};
fn main() {
    let f = std::env::args().nth(1).expect("нужен файл");
    let mut m = Memory::new();
    let kind = std::env::args().nth(2).and_then(|k| axmv2::kinds::by_name(&k));
    m.ingest_as("x", &std::fs::read(f).unwrap(), kind).unwrap();
    let mut s = String::new();
    for &x in m.row.iter() { if x != NONE { s += &m.store.text(x); s.push('\u{1}') } }
    print!("{s}");
}
