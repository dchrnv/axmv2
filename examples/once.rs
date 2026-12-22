//! Что такое слова, встреченные один раз: `once <файл>`.
//! Делит их на варианты (сложены из частей, известных по другим словам) и
//! странные; затем проверяет, узнаются ли по частям слова, которых не было.
use axmv2::{store::*, Memory};
use std::collections::{HashMap, HashSet};
fn main() {
    let b = std::fs::read(std::env::args().nth(1).expect("нужен файл")).unwrap();
    let mut m = Memory::new();
    m.ingest("всё", &b).unwrap();
    let long = |m: &Memory, p: Id| m.signs_of(p).len();
    let mut used: HashMap<Id, u32> = HashMap::new();
    for (_, s) in m.splits() { for &p in s.iter().collect::<HashSet<_>>() { *used.entry(p).or_default() += 1 } }
    let (mut once, mut variant, mut half) = (0, 0, 0);
    let (mut ex_v, mut ex_s) = (vec![], vec![]);
    let mut ids: Vec<_> = m.splits().map(|x| x.0).collect();
    ids.sort();
    for w in ids {
        if m.count[w as usize] != 1 { continue }
        once += 1;
        let s = m.split_of(w).unwrap();
        let all: usize = s.iter().map(|&p| long(&m, p)).sum();
        let known: usize = s.iter().filter(|p| long(&m, **p) > 1 && used[p] > 1).map(|&p| long(&m, p)).sum();
        let show = s.iter().map(|&p| m.store.text(p)).collect::<Vec<_>>().join("·");
        let stem = s.iter().any(|p| long(&m, *p) >= 3 && used[p] > 1);
        if stem && known * 3 >= all * 2 { variant += 1; ex_v.push(show) } else if known * 2 >= all { half += 1 } else { ex_s.push(show) }
    }
    let types = m.splits().count();
    println!("разных слов {types}, из них один раз {once} ({:.0} %)", once as f64 * 100.0 / types as f64);
    println!("варианты известного {variant}, наполовину {half}, странные {}", ex_s.len());
    println!("варианты: {}", ex_v.iter().step_by(ex_v.len() / 14 + 1).cloned().collect::<Vec<_>>().join(", "));
    println!("странные: {}", ex_s.iter().step_by(ex_s.len() / 18 + 1).cloned().collect::<Vec<_>>().join(", "));
    // Слова последней пятой части, которых не было в первых четырёх.
    let mut c = b.len() * 4 / 5;
    while b[c] & 0xc0 == 0x80 { c += 1 }
    let mut h = Memory::new();
    h.ingest("начало", &b[..c]).unwrap();
    let mut new: Vec<Vec<u8>> = h.read(&b[c..]).into_iter().filter(|u| !u.edge && u.id.is_none()).map(|u| u.bytes).collect();
    new.sort();
    new.dedup();
    let kin = new.iter().filter(|w| !h.forms(&axmv2::memory::Unit { bytes: w.to_vec(), id: None, edge: false }).is_empty()).count();
    println!("новых слов в продолжении {}, из них нашли родню {kin}", new.len());
}
