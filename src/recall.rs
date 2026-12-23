//! Припоминание. Паспорт:
//! кто: достаёт из прочитанного цельные отрывки по вопросу, для того, кто будет по ним отвечать;
//! принимает: память, вопрос и сколько отрывков нужно;
//! отдаёт: отрывки по убыванию близости: какой текст, откуда и докуда;
//! зовёт: memory, store;
//! меняет: ничего;
//! не делает: не отвечает на вопрос сам и не пересказывает;
//! при замене: свободно; проверка `whole_passages` в `tests/invariants.rs`: отрывок стоит в тексте дословно, списки и оглавления уступают связному тексту.
//!
//! От `ask` отличается длиной и отбором: `ask` показывает строку вокруг
//! места, здесь берётся около семисот знаков от начала предложения, не больше
//! двух отрывков из одного текста.

use crate::{memory::Memory, store::*};
use std::collections::HashSet;

/// Ширина окна, в котором сходятся слова вопроса, в вещах ряда.
const WIDE: u32 = 120;
/// Длина отрывка в байтах; русская буква занимает два.
const LONG: usize = 1300;
/// Сколько отрывков берётся из одного текста.
const SAME: usize = 2;
/// Сколько лучших мест рассматривается.
const LOOK: usize = 400;
/// Отрывок слабее лучшего больше чем вдвое скорее собьёт, чем поможет.
const WEAK: f64 = 0.5;

pub struct Passage { pub piece: usize, pub from: u32, pub to: u32, pub score: f64 }
impl Passage {
    pub fn text(&self, m: &Memory) -> String { m.text(self.from, self.to).split_whitespace().collect::<Vec<_>>().join(" ").trim_start_matches([')', ']', '»', '.', ',', ';', ' ']).into() }
    /// Место в тексте в процентах.
    pub fn at(&self, m: &Memory) -> u32 { let p = &m.pieces[self.piece]; ((self.from - p.start) as u64 * 100 / (p.end - p.start).max(1) as u64) as u32 }
}

pub fn recall(m: &Memory, q: &str, top: usize) -> Vec<Passage> {
    let n = m.words.max(1) as f64;
    let mut had = HashSet::new();
    let mut terms: Vec<(f64, Vec<(Id, f64)>)> = vec![];
    for u in m.read(q.as_bytes()).iter().filter(|u| !u.edge) {
        let mut f = m.forms(u);
        f.retain(|x| had.insert(x.0));
        let total: u32 = f.iter().map(|x| m.count[x.0 as usize]).sum();
        if total > 0 { terms.push(((n / total as f64).log2().max(0.0), f)) }
    }
    // Слова, которые есть везде («что», «как»), почти ничего не решают.
    let best = terms.iter().fold(0f64, |a, t| a.max(t.0));
    for t in &mut terms { t.0 = (t.0 - best / 2.0).max(0.1) }
    let mut hits: Vec<(u32, usize, f64)> = vec![];
    for (i, (_, f)) in terms.iter().enumerate() { for &(id, k) in f { hits.extend(m.at(id).take(20_000).map(|p| (p, i, k))) } }
    hits.sort_unstable_by_key(|h| (h.0, h.1));
    let mut sum = vec![0f64; terms.len()];
    let (mut cand, mut lo) = (Vec::<(f64, u32, u32)>::new(), 0);
    for i in 0..hits.len() {
        sum[hits[i].1] += hits[i].2;
        while hits[i].0 - hits[lo].0 > WIDE { sum[hits[lo].1] -= hits[lo].2; lo += 1 }
        // Второе и третье упоминание прибавляют всё меньше.
        let s: f64 = sum.iter().zip(&terms).filter(|x| *x.0 > 1e-6).map(|(k, t)| t.0 * k * 2.2 / (k + 1.2)).sum();
        cand.push((s, hits[lo].0, hits[i].0));
    }
    cand.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    // Соседние окна говорят об одном месте.
    let mut near = HashSet::new();
    cand.retain(|c| m.piece_at(c.1) == m.piece_at(c.2) && near.insert(c.1 / WIDE));
    cand.truncate(LOOK);
    let mut out: Vec<Passage> = cand.iter().map(|&(s, a, b)| {
        let (from, to) = around(m, a, b);
        Passage { piece: m.piece_at(a), from, to, score: s * prose(&m.text(from, to)) }
    }).collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.from.cmp(&b.from)));
    let floor = out.first().map_or(0.0, |p| p.score * WEAK);
    out.retain(|p| p.score >= floor);
    let mut taken: Vec<(usize, u32, u32)> = vec![];
    out.retain(|p| {
        let ok = taken.len() < top && taken.iter().filter(|t| t.0 == p.piece).count() < SAME && taken.iter().all(|t| p.to <= t.1 || p.from >= t.2);
        if ok { taken.push((p.piece, p.from, p.to)) }
        ok
    });
    out
}

/// Отрывок вокруг найденного: от начала предложения до конца предложения.
fn around(m: &Memory, a: u32, b: u32) -> (u32, u32) {
    let size = |x: Id| m.store.size(x) as usize;
    let stop = |i: u32| { let x = m.row[i as usize]; x != NONE && m.store.on(x, GAP) && { let t = m.store.bytes(x); t.iter().any(|c| b".!?\n".contains(c)) || t.starts_with("…".as_bytes()) } };
    let p = &m.pieces[m.piece_at(a)];
    let (mut from, mut to) = (a, b + 1);
    let mut left = LONG.saturating_sub((a..b).map(|i| m.row[i as usize]).filter(|&x| x != NONE).map(size).sum());
    let mut start = None;
    // Назад не дальше трети: ответ чаще стоит после названия.
    let mut back = (left / 3).max(300);
    while from > p.start && back > 0 && m.row[from as usize - 1] != NONE {
        if stop(from - 1) { start = Some(from); if back < left / 6 { break } }
        from -= 1;
        back = back.saturating_sub(size(m.row[from as usize]));
    }
    if from > p.start { from = start.unwrap_or(from) }
    let mut end = None;
    while to < p.end && left > 0 && m.row[to as usize] != NONE {
        if stop(to) { end = Some(to + 1) }
        left = left.saturating_sub(size(m.row[to as usize]));
        to += 1;
    }
    if to < p.end { to = end.unwrap_or(to) }
    (from, to)
}

/// Насколько это связный текст: оглавления, таблицы и списки литературы
/// держатся на точках, цифрах, заглавных и коротких обрывках.
fn prose(t: &str) -> f64 {
    let (mut letters, mut all, mut big, mut words) = (0f64, 0f64, 0f64, 0f64);
    for w in t.split_whitespace() {
        for c in w.chars() { all += 1.0; if c.is_alphabetic() { letters += 1.0 } }
        if let Some(c) = w.chars().find(|c| c.is_alphabetic()) { words += 1.0; if c.is_uppercase() { big += 1.0 } }
    }
    let share = |x: f64, bad: f64, good: f64| ((x - bad) / (good - bad)).clamp(0.0, 1.0);
    0.3 + 0.7 * share(letters / all.max(1.0), 0.6, 0.88) * share(big / words.max(1.0), 0.5, 0.25)
}
