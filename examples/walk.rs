//! Один путь вместо многих замеров: пустая память читает файлы по очереди,
//! после каждого задаются одни и те же вопросы.
//! `walk <папка памяти> <текст для проверки> <файлы по порядку…>`
//! Текст для проверки в память не попадает: по нему видно, сколько чужих слов
//! память уже знает и сколько складывает сама.
use axmv2::{assemble::WEAK, disk::Disk, store::*, Memory};
use std::collections::{BTreeSet, HashSet};

const ASK: [&str; 4] = ["душа", "карта", "сила", "ночь"];

fn short(p: &str) -> &str { p.rsplit('/').next().unwrap() }
fn find(m: &Memory, w: &str) -> Option<Id> {
    match &m.read(w.as_bytes())[..] { [u] => u.id.filter(|&i| m.count.get(i as usize).is_some_and(|&c| c > 0)), _ => None }
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let exam = std::fs::read_to_string(&a[1]).unwrap();
    let exam: BTreeSet<String> = exam.split(|c: char| !c.is_alphabetic()).filter(|w| w.chars().count() >= 4).map(|w| w.to_lowercase()).collect();
    let mut d = Disk::open(&a[0]).unwrap();
    assert!(d.mem.pieces.is_empty(), "память не пуста");
    println!("память пуста, слов в проверке {}", exam.len());
    for f in &a[2..] {
        let was = d.mem.store.shelf.clone();
        let old = |i: Id| was.get(i as usize).is_some_and(|s| s & WORD != 0);
        let t = std::time::Instant::now();
        let r = d.ingest(f, &std::fs::read(f).unwrap(), None).unwrap();
        let t = t.elapsed();
        let m = &d.mem;
        println!("\n=== {} ===", short(f));
        if r.again { println!("уже прочитан"); continue }
        let p = &m.pieces[r.piece];
        let edges = &m.rules[p.rule as usize].edges;
        let row: Vec<Id> = m.row[p.start as usize..p.end as usize].iter().copied().filter(|&x| m.is_word_in(x, edges)).collect();
        let types: HashSet<Id> = row.iter().copied().collect();
        let know = row.iter().filter(|&&x| old(x)).count();
        println!("{}, {:.1?}. Разных слов {}, из них знакомы по прежним файлам {}; в тексте знакомо {:.0} % мест", axmv2::kinds::ALL.iter().find(|k| k.0 == m.rules[p.rule as usize].kind).map_or("", |k| k.2), t, types.len(), types.iter().filter(|&&x| old(x)).count(), 100.0 * know as f64 / row.len().max(1) as f64);
        let on = |s: u8| m.store.shelf.iter().filter(|&&x| x & s != 0).count();
        // Слова, которые стоят хотя бы в двух файлах: через них файлы связаны.
        let mut seen = vec![(u32::MAX, false); m.store.len()];
        for (i, p) in m.pieces.iter().enumerate() {
            let e = &m.rules[p.rule as usize].edges;
            for &x in &m.row[p.start as usize..p.end as usize] {
                if x == NONE { continue }
                let s = &mut seen[x as usize];
                if s.0 == u32::MAX { if m.is_word_in(x, e) { s.0 = i as u32 } } else if s.0 != i as u32 && !s.1 && m.is_word_in(x, e) { s.1 = true }
            }
        }
        println!("всего: частей {}, слов {}, связок {}; общих слов между файлами {}; память {} МБ", on(PART), on(WORD), on(PHRASE), seen.iter().filter(|s| s.1).count(), m.ram() / 1_000_000);
        let (yes, not): (Vec<&String>, Vec<&String>) = exam.iter().partition(|w| find(m, w).is_some());
        let made = m.would_make_all(&not.iter().map(|w| w.as_bytes()).collect::<Vec<_>>());
        let no: Vec<&str> = not.iter().zip(&made).filter(|x| !x.1.as_ref().is_some_and(|v| v.score >= WEAK)).map(|x| x.0.as_str()).collect();
        let (k, s) = (yes.len(), not.len() - no.len());
        let new: Vec<&str> = not.iter().map(|w| w.as_str()).filter(|w| !no.contains(w)).collect();
        println!("ПРОВЕРКА знает {k}, складывает {s}, чужих {}: {}", no.len(), no.iter().step_by(no.len() / 8 + 1).copied().collect::<Vec<_>>().join(", "));
        println!("  сложенные: {}", new.iter().step_by(new.len() / 10 + 1).copied().collect::<Vec<_>>().join(", "));
        for w in ASK {
            let Some(id) = find(m, w) else { println!("  {w}: не встречалось"); continue };
            let kin = m.kin(id);
            let t = |v: Vec<Id>| v.iter().map(|&i| m.store.text(i)).collect::<Vec<_>>().join(", ");
            let near: Vec<Id> = m.near(&[(id, 1.0)], 6).iter().map(|x| x.0).collect();
            let v = m.phrases(id, 12);
            let of = |p: u32| short(&m.pieces[m.piece_at(p)].name);
            let two = v.iter().filter(|s| of(s.left.0) != of(s.right.0)).count();
            println!("  {w}: мест {}, родни {} ({}); рядом: {}; фраз {}, из двух файлов {two}", m.count[id as usize], kin.len(), t(kin.iter().copied().take(5).collect()), t(near), v.len());
            for s in v.iter().filter(|s| of(s.left.0) != of(s.right.0)).take(2).chain(v.first()) {
                let [l, j, r] = m.spliced_text(s).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "));
                println!("      {l} [{j}] {r}  ← {} + {}", of(s.left.0), of(s.right.0));
            }
        }
    }
    let m = &d.mem;
    let bad: Vec<_> = a[2..].iter().filter(|f| { let b = std::fs::read(f).unwrap(); !m.pieces.iter().any(|p| p.bytes as usize == b.len() && m.piece_bytes(p) == b) }).collect();
    d.checkpoint().unwrap();
    println!("\nвозврат байт в байт: {} из {}", a.len() - 2 - bad.len(), a.len() - 2);
}
