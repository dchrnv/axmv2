//! Проверка сна: не забывает ли чутьё прежнее, если учится книга за книгой.
//!
//! cargo run --release --example nights <папка памяти>
//!
//! Сравниваются два чутья: выученное сразу на всём и выученное по одному
//! тексту за сон. Последняя пятая часть каждого текста скрыта; вопрос тот же,
//! что в `goal`: какое из продолжений слова ведёт к цели.
use axmv2::{disk::Disk, focus::Focus, sense::{Sense, Study}, store::Id, Memory};
use std::time::Instant;

struct Dice(u64);
impl Dice { fn below(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 % n as u64) as usize } }

/// Доля верных продолжений, окна 10 и 25 вместе.
fn forks(m: &Memory, s: Option<&Sense>, k: usize) -> Option<f64> {
    let p = &m.pieces[k];
    let edges = &m.rules[p.rule as usize].edges;
    let w: Vec<usize> = (p.start as usize..p.end as usize).filter(|&i| m.is_word_in(m.row[i], edges)).collect();
    let cut = w.len() * 4 / 5;
    if w.len() - cut < 10_000 { return None }
    let mut r = Dice(424242);
    let ids = |a: usize, b: usize| -> Vec<Id> { w[a..b].iter().map(|&i| m.row[i]).collect() };
    let (mut n, mut hit) = (0.0, 0.0);
    for l in [10, 25] {
        for _ in 0..1500 {
            let i = cut + r.below(w.len() - 80 - cut);
            let at: Vec<usize> = m.at(m.row[w[i]]).map(|x| x as usize).filter(|&x| x >= w[cut] && x < w[w.len() - 80] && x.abs_diff(w[i]) > 300).collect();
            if at.len() < 2 { continue }
            let mut other: Vec<usize> = (0..9).map(|_| at[r.below(at.len())]).collect();
            other.sort_unstable();
            other.dedup();
            let Some(f) = Focus::of(m, s, &ids(i + 6 + l, i + 41 + l)) else { continue };
            let own = f.window(w[i], l);
            n += 1.0;
            hit += other.iter().all(|&x| f.window(x, l) < own) as u8 as f64;
        }
    }
    Some(hit / n)
}

fn main() {
    let d = Disk::open(std::env::args().nth(1).unwrap()).unwrap();
    let m = &d.mem;
    let t = Instant::now();
    let whole = Sense::default().learn(m, 0.8, |_, _| ());
    println!("сразу на всём: {:.0?}", t.elapsed());
    let mut s = Sense::default();
    let mut first = vec![None; m.pieces.len()];
    for k in 0..m.pieces.len() {
        if !whole.learned.contains(&m.pieces[k].hash) { continue }
        let t = Instant::now();
        let mut study = Study::new(s, m, &m.pieces[..=k], 0.8);
        while study.step() {}
        s = study.done();
        first[k] = forks(m, Some(&s), k);
        println!("сон после {}: {:.1?}, знает {}", m.pieces[k].name, t.elapsed(), s.len());
    }
    // Ещё пять снов на одном прежнем: не разъедает ли повторение.
    let mut old = s.clone();
    for _ in 0..5 { old = old.learn(m, 0.8, |_, _| ()) }
    println!("текст: по словам | после своего сна | после всех снов | ещё пять снов | сразу на всём");
    for k in 0..m.pieces.len() {
        let Some(own) = first[k] else { continue };
        let f = |s| forks(m, s, k).unwrap();
        println!("{}: {:.3} | {own:.3} | {:.3} | {:.3} | {:.3}", m.pieces[k].name, f(None), f(Some(&s)), f(Some(&old)), f(Some(&whole)));
    }
}
