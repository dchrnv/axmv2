//! Проверка сборки фраз: `phrases <книга> [другие тексты…]`. Последняя пятая
//! часть книги прячется. Смотрится место стыка: слово до середины, середина и
//! слово после неё. Есть ли такое место там, чего память не читала.
//! Контроль: то же начало и середина, а слово после взято от чужой сборки.
use axmv2::{memory::Memory, store::*};
use std::collections::{HashMap, HashSet};

fn words(t: &str) -> Vec<String> { t.split(|c: char| !c.is_alphabetic() && c != '-').filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect() }
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let b = std::fs::read(&a[0]).unwrap();
    let mut c = b.len() * 4 / 5;
    while b[c] & 0xc0 == 0x80 { c += 1 }
    let mut m = Memory::new();
    m.ingest("начало", &b[..c]).unwrap();
    println!("концы фраз: {:?}", m.enders(0).iter().map(|&e| m.store.text(e)).collect::<String>());
    let mut rest = words(&String::from_utf8_lossy(&b[c..]));
    for f in &a[1..] { rest.extend(words(&String::from_utf8_lossy(&std::fs::read(f).unwrap()))) }
    let mut test: HashMap<usize, HashSet<&[String]>> = HashMap::new();
    for n in 4..=8 { test.insert(n, rest.windows(n).collect()); }
    let mut seeds: Vec<Id> = (256..m.store.len() as Id).filter(|&i| m.store.on(i, WORD) && m.is_word(i) && m.count[i as usize] >= 8 && m.store.text(i).chars().count() >= 5).collect();
    seeds.sort_by_key(|&i| (i as u64).wrapping_mul(0x9e3779b97f4a7c15));
    seeds.truncate(300);
    let t = std::time::Instant::now();
    let mut all = vec![];
    let mut none = 0;
    for &w in &seeds { let v = m.phrases_from(w, 10, 0.0); if v.is_empty() { none += 1 } all.extend(v.into_iter().map(|s| (w, s))) }
    println!("слов {}, без сборки {none}, фраз {}, {:?} на слово", seeds.len(), all.len(), t.elapsed() / seeds.len() as u32);
    let parts: Vec<[Vec<String>; 3]> = all.iter().map(|x| m.spliced_text(&x.1).map(|t| words(&t))).collect();
    let mut bands: std::collections::BTreeMap<u32, [u32; 3]> = Default::default();
    for (i, (_, s)) in all.iter().enumerate() {
        let [l, j, r] = &parts[i];
        let other = &parts[(i * 7919 + 13) % parts.len()][2];
        let hit = |r: &Vec<String>| {
            let mut g: Vec<String> = l.last().into_iter().cloned().collect();
            g.extend(j.iter().cloned());
            g.extend(r.first().cloned());
            test.get(&g.len()).is_some_and(|t| t.contains(&g[..])) as u32
        };
        let e = bands.entry((s.score / 8.0).min(9.0) as u32 * 8).or_default();
        e[0] += 1; e[1] += hit(r); e[2] += hit(other);
    }
    for (k, e) in &bands { println!("счёт {k}+: фраз {}, место стыка найдено {} ({:.2}%), контроль {}", e[0], e[1], 100.0 * e[1] as f64 / e[0] as f64, e[2]) }
    let step = (all.len() / 40).max(1);
    for i in (0..all.len()).step_by(step) { let [l, j, r] = m.spliced_text(&all[i].1).map(|t| t.replace(['\n', '\u{c}'], " ")); println!("{:.0} ({}) {l}[{j}]{r}", all[i].1.score, m.store.text(all[i].0)) }
}
