//! Искалка частей слова. Паспорт:
//! кто: находит корни, приставки и окончания, ничего о них не зная;
//! принимает: разные слова (каждое один раз) как ряды знаков и прежний счёт частей;
//! отдаёт: лучший разбор каждого слова на части;
//! зовёт: seek_repeats, store;
//! меняет: ничего;
//! не делает: не судит о смысле: корень для неё это часть, которая окупает своё место;
//! при замене: после замены память перечитывается (`reread`).
//!
//! Кандидатов даёт искалка повторов, лишних отсеивает разбор: слово режется
//! самым дешёвым способом, часть остаётся, если окупает своё место на полке.

use crate::seek_repeats::{seek, Ask};
use crate::store::Id;
use std::collections::HashMap;

/// Сколько раз часть стоит в разборах.
type Stock = HashMap<Vec<Id>, u32>;

#[derive(Clone, Default)]
pub struct Parts {
    cost: HashMap<Vec<Id>, f32>,
    unknown: f32,
    /// Можно ли оставить ряд целым.
    whole: bool,
    long: usize,
}

/// Самая длинная часть слова, в знаках.
pub const LONG: usize = 24;
/// Насколько прочно держится слово сплошного письма, в битах: пара знаков и
/// длиннее. Подобрано на размеченном китайском тексте (SPEC.md, раздел 7).
const GLUE_PAIR: f32 = 4.0;
const GLUE: f32 = 12.0;

/// Цена части, стоявшей в разборах `n` раз из `total`, и цена незнакомой.
pub fn price(total: u64, n: u32) -> f32 { ((total as f32 + 1.0) / (n as f32 + 0.5)).log2() }
pub fn unknown(total: u64) -> f32 { (total as f32 + 1.0).log2() + 4.0 }

/// Самый дешёвый разбор. Цену части называет `cost`: таблица или память.
pub fn cheapest(w: &[Id], whole: bool, long: usize, unknown: f32, cost: impl Fn(&[Id]) -> Option<f32>) -> Vec<Vec<Id>> {
    let n = w.len();
    let mut best = vec![(f32::INFINITY, 0usize); n + 1];
    best[0] = (0.0, 0);
    for i in 0..n {
        for j in i + 1..=(i + long).min(n) {
            if j - i == n && n > 1 && !whole { continue }
            let c = match cost(&w[i..j]) {
                Some(c) => c,
                None if j == i + 1 => unknown,
                None => continue,
            };
            if best[i].0 + c < best[j].0 { best[j] = (best[i].0 + c, i) }
        }
    }
    let (mut out, mut j) = (vec![], n);
    while j > 0 { let i = best[j].1; out.push(w[i..j].to_vec()); j = i }
    out.reverse();
    out
}

impl Parts {
    /// Самый дешёвый разбор.
    pub fn split(&self, w: &[Id]) -> Vec<Vec<Id>> { cheapest(w, self.whole, self.long, self.unknown, |q| self.cost.get(q).copied()) }

    /// Слово, которое легко складывается из других слов, это уже связка: её
    /// найдёт искалка повторов. Остаётся то, что держится прочнее.
    fn loosen(&mut self) {
        self.whole = false;
        let loose: Vec<Vec<Id>> = self.cost.iter().filter(|(x, _)| x.len() > 1).filter(|(x, &c)| {
            let bits: f32 = self.split(x).iter().map(|q| self.cost.get(q).copied().unwrap_or(self.unknown)).sum();
            bits - c < if x.len() == 2 { GLUE_PAIR } else { GLUE }
        }).map(|x| x.0.clone()).collect();
        self.whole = true;
        for x in loose { self.cost.remove(&x); }
    }

    /// `past`: опыт прежних разборов. Из него берётся только то, что в этих
    /// словах встречается, поэтому чужой язык учёбе не мешает.
    pub fn learn(words: &[Vec<Id>], past: Option<&dyn Fn(&[Id]) -> Option<u32>>, whole: bool, long: usize) -> Parts {
        let mut row = vec![];
        for w in words { row.extend_from_slice(w); row.push(u32::MAX) }
        let mut freq: HashMap<Id, u32> = HashMap::new();
        row.iter().for_each(|&s| *freq.entry(s).or_default() += 1);
        let total = row.len() as f32;
        let cost: Vec<f32> = row.iter().map(|s| if *s == u32::MAX { f32::NAN } else { (total / freq[s] as f32).log2() }).collect();
        let mut busy = vec![false; row.len()];
        let found = seek(&Ask { row: &row, cost: &cost, weak: &|_| false, fresh: 0, max_len: long, min_gain: 0.0, all: true }, &mut busy);
        let mut base = Stock::new();
        if let Some(past) = past {
            for w in words {
                for i in 0..w.len() { for j in i + 1..=(i + long).min(w.len()) {
                    if !base.contains_key(&w[i..j]) { if let Some(c) = past(&w[i..j]) { base.insert(w[i..j].to_vec(), c); } }
                } }
            }
        }
        let known = base.values().map(|&c| c as f32).sum::<f32>();
        let mut p = Parts { cost: HashMap::new(), unknown: 20.0, whole, long };
        for (&s, &c) in &freq { if s != u32::MAX { p.cost.insert(vec![s], (total / c as f32).log2()); } }
        let spelled = |x: &[Id]| x.iter().map(|s| (total / *freq.get(s).unwrap_or(&1) as f32).log2()).sum::<f32>();
        for f in &found {
            let a = f.at[0] as usize;
            p.cost.insert(row[a..a + f.len as usize].to_vec(), (total / f.times as f32).log2());
        }
        for (k, &c) in &base {
            let c = ((known + total) / (c as f32 + 0.5)).log2();
            p.cost.entry(k.clone()).and_modify(|x| *x = x.min(c)).or_insert(c);
        }
        for round in 0..7 {
            let mut cnt = Stock::new();
            let mut t = known + 1.0;
            for w in words { for q in p.split(w) { *cnt.entry(q).or_default() += 1; t += 1.0 } }
            p.cost.retain(|x, c| {
                let k = cnt.get(x).copied().unwrap_or(0) as f32;
                let was = base.get(x).copied().unwrap_or(0) as f32;
                *c = (t / (k + was + 0.5)).log2();
                x.len() == 1 || was > 0.0 || (k >= 2.0 && k * (spelled(x) - *c) > spelled(x) * if round < 2 { 0.5 } else { 1.0 })
            });
            p.unknown = t.log2() + 4.0;
            if whole && round >= 2 { p.loosen() }
        }
        p
    }
}
