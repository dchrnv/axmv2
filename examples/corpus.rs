//! Прогон файлов: по одному (`one`) или в одну память (`all`).
use axmv2::{store::*, Memory};
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut m = Memory::new();
    for f in &a[1..] {
        if a[0] == "one" { m = Memory::new() }
        let b = std::fs::read(f).unwrap();
        let t = Instant::now();
        let r = m.ingest(f.rsplit('/').next().unwrap(), &b).unwrap();
        let dt = t.elapsed();
        let p = &m.pieces[r.piece];
        let same = m.piece_bytes(p) == b;
        let e: String = m.rules[p.rule as usize].edges.iter().map(|&e| m.store.text(e).replace('\n', "⏎")).collect();
        println!("## {}{} {} КБ | {dt:.2?} | возврат {} | знаков {} частей {} слов {} связок {} | память {} МБ | {}, правило {} «{e}»", if r.again { "уже знаю: " } else { "" }, p.name, b.len() / 1024, if same { "точный" } else { "ОШИБКА" }, r.born[0], r.born[1], r.born[2], r.born[3], m.ram() >> 20, axmv2::kinds::title(m.rules[p.rule as usize].kind), p.rule);
        if a[0] == "one" {
            for (n, s) in [("части", PART), ("слова", WORD), ("связки", PHRASE)] {
                let mut v: Vec<Id> = (256..m.store.len() as Id).filter(|&i| m.store.on(i, s) && !m.store.on(i, SIGN)).collect();
                let mut u = std::collections::HashMap::new();
                for x in m.split.values() { for &p in x { *u.entry(p).or_insert(0u32) += 1 } }
                v.sort_by_key(|&i| std::cmp::Reverse(if s == PART { u.get(&i).copied().unwrap_or(0) } else { m.count[i as usize] }));
                println!("  {n}: {}", v.iter().take(22).map(|&i| m.store.text(i).replace('\n', "⏎").chars().take(50).collect::<String>()).collect::<Vec<_>>().join(" | "));
            }
        }
    }
    if a[0] == "all" {
        let t = Instant::now();
        let s = m.save();
        println!("снимок {} МБ за {:.2?}", s.len() >> 20, t.elapsed());
        let t = Instant::now();
        let k = Memory::load(&s).unwrap();
        println!("открыт за {:.2?}, вещей {}, слов в ряду {}", t.elapsed(), k.store.len(), k.words);
        for q in ["Шут", "Sicilian Defence", "曹操", "Кришна", "import asyncio", "def __init__(self", "for i in range(", "try:\n", "Magnus Carlsen", "Order of the Phoenix", "Nf6 2.c4 g6", "玄德", "qd dc"] {
            let t = Instant::now();
            let (_, p, near) = k.ask(q, 2);
            println!("? {q} | {:.1?} | рядом: {}", t.elapsed(), near.iter().take(8).map(|x| k.store.text(x.0)).collect::<Vec<_>>().join(", "));
            for x in p { println!("   [{}] {}", k.pieces[x.piece].name, k.text(x.from, x.to).replace('\n', " ").chars().take(150).collect::<String>()) }
        }
    }
}
