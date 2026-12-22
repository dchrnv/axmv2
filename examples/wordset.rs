//! Замер: что даёт набор слов. Две памяти читают один текст, вторая перед ним
//! ещё и словарь. Спрашивают слова чужой книги: известно, складывается, нет.
//! Контроль: склейка начала одного слова и конца другого, которой нет нигде.
//! wordset <словарь> <текст> <чужая книга>
use axmv2::memory::Memory;
use std::collections::BTreeSet;
use std::time::Instant;

fn words(t: &str) -> BTreeSet<String> {
    t.split(|c: char| !c.is_alphabetic()).filter(|w| w.chars().count() >= 5 && w.chars().all(|c| ('а'..='я').contains(&c) || c == 'ё')).map(String::from).collect()
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let r = |i: usize| String::from_utf8_lossy(&std::fs::read(&a[i]).unwrap()).into_owned();
    let (dict, text, other) = (r(1), r(2), r(3));
    let all: BTreeSet<String> = words(&dict).into_iter().chain(words(&text)).chain(words(&other)).collect();
    // Слово, встреченное в книге дважды: так отсеиваются ошибки распознавания.
    let mut n = std::collections::HashMap::<&str, u32>::new();
    other.split(|c: char| !c.is_alphabetic()).for_each(|w| *n.entry(w).or_default() += 1);
    let real: Vec<String> = words(&other).into_iter().filter(|w| n[&w[..]] >= 2).collect();
    let step = |k: usize, i: usize| (i * 7919 + k) % real.len();
    let real_s: Vec<&String> = (0..400).map(|i| &real[step(0, i)]).collect();
    let fake: Vec<String> = (0..).filter_map(|i| {
        let (x, y): (Vec<char>, Vec<char>) = (real[step(1, i)].chars().collect(), real[step(5000, i * 3)].chars().collect());
        let w: String = x[..x.len() - 2].iter().chain(&y[y.len() - 2..]).collect();
        (!all.contains(&w)).then_some(w)
    }).take(400).collect();
    for (name, with) in [("только текст", false), ("словарь и текст", true)] {
        let mut m = Memory::new();
        if with { m.ingest("словарь", dict.as_bytes()).unwrap(); }
        m.ingest("текст", text.as_bytes()).unwrap();
        let t = Instant::now();
        let have: BTreeSet<String> = if with { words(&dict).into_iter().chain(words(&text)).collect() } else { words(&text) };
        let (mut k, mut s, mut u) = (0, 0, vec![]);
        for w in &real_s { if have.contains(*w) { k += 1 } else if m.would_make(w.as_bytes()).is_some_and(|v| v.score >= axmv2::assemble::WEAK) { s += 1 } else { u.push(w.as_str()) } }
        let f = fake.iter().filter(|w| m.would_make(w.as_bytes()).is_some_and(|v| v.score >= axmv2::assemble::WEAK)).count();
        println!("{name}: известно {k}, складывается {s}, нет {} из {}; контроль складывается {f} из 400; {:?}", u.len(), real_s.len(), t.elapsed());
        println!("  нет: {}", u.iter().take(25).copied().collect::<Vec<_>>().join(", "));
    }
}
