//! Проверка узоров: сколько их в потоке и сколько в том же потоке, где слова
//! переставлены внутри каждых 32.
//!
//! cargo run --release --example frames <папка памяти> [сколько примеров]
use axmv2::{disk::Disk, seek_frames::seek, store::Id};
use std::collections::HashMap;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let d = Disk::open(&a[0]).unwrap();
    let m = &d.mem;
    let show: usize = a.get(1).map_or(3, |x| x.parse().unwrap());
    let mut forms: HashMap<String, Vec<String>> = HashMap::new();
    for p in &m.pieces {
        let edges = &m.rules[p.rule as usize].edges;
        let w: Vec<Id> = m.row[p.start as usize..p.end as usize].iter().copied().filter(|&i| m.is_word_in(i, edges)).take(1_500_000).collect();
        let t = std::time::Instant::now();
        let f = seek(&w);
        let t = t.elapsed();
        let mut z = w.clone();
        let mut r = 99991u64;
        for b in z.chunks_mut(32) { for i in (1..b.len()).rev() { r ^= r << 13; r ^= r >> 7; r ^= r << 17; b.swap(i, (r % (i as u64 + 1)) as usize) } }
        let mut n: HashMap<String, usize> = HashMap::new();
        for x in &f { *n.entry(x.form()).or_default() += 1; let v = forms.entry(x.form()).or_default(); if v.last() != Some(&p.name) { v.push(p.name.clone()) } }
        let mut n: Vec<_> = n.into_iter().collect();
        n.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        println!("\n{}: слов {}, узоров {}, в перемешанном {}, разных строений {}, {t:.0?}\n   {}", p.name, w.len(), f.len(), seek(&z).len(), n.len(), n.iter().take(8).map(|x| format!("{} {}", x.0, x.1)).collect::<Vec<_>>().join("  "));
        let text = |a: usize, n: usize| w[a..a + n].iter().map(|&i| m.store.text(i)).collect::<Vec<_>>().join(" ");
        for x in f.iter().step_by((f.len() / show.max(1)).max(1)).take(show) { let l = x.len(); println!("      {} {:.0}: {} | {}", x.form(), x.gain, text(x.a as usize, l.0), text(x.b as usize, l.1)) }
    }
    let mut v: Vec<_> = forms.iter().collect();
    v.sort_by_key(|x| (std::cmp::Reverse(x.1.len()), x.0.len(), x.0.clone()));
    println!("\nвсего разных строений {}; в скольких потоках каждое:\n{}", v.len(), v.iter().take(24).map(|x| format!("{} {}", x.0, x.1.len())).collect::<Vec<_>>().join("  "));
}
