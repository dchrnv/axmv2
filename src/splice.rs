//! Сборка фраз. Паспорт:
//! кто: складывает фразу, которой не было, из двух бывших;
//! принимает: слово, вокруг которого собирать;
//! отдаёт: начало одной фразы, общую середину и конец другой, с местами и счётом;
//! зовёт: memory, store;
//! меняет: ничего;
//! не делает: не проверяет смысл целой фразы; собранное в память не попадает;
//! при замене: перечитывать память не нужно; пороги проверяются замером `phrases`.
//!
//! Вызывается как метод памяти (`phrases`), поэтому в командах терминала
//! модуль по имени не назван.
//!
//! Стык ставится на общей середине из двух слов и длиннее. Конец второй фразы
//! подходит к первой тем вернее, чем больше похоже то, что стоит у середины в
//! обеих: те же слова или слова с тем же окончанием (SPEC.md, раздел 7).

use crate::memory::Memory;
use crate::store::{Id, NONE, PHRASE, SIGN};
use std::collections::{HashMap, HashSet};

/// Середина обязана нести смысл: столько весят два её слова вместе, в долях
/// от веса двух слов, встреченных по разу.
const JOINT: f64 = 0.45;
/// Счёт сходства, ниже которого сборка не предлагается.
pub const WEAK: f64 = 8.0;
pub const SURE: f64 = 16.0;
/// Сколько мест слова и середины просматривается.
const PLACES: usize = 240;
/// Длина фразы в словах.
const SHORT: usize = 5;
const LONG: usize = 40;

/// Участки ряда: начало, середина, конец. Начало и конец из разных фраз.
pub struct Spliced { pub left: (u32, u32), pub joint: (u32, u32), pub right: (u32, u32), pub score: f64 }

/// Фраза: участок ряда и места слов в нём.
struct Line { from: usize, to: usize, words: Vec<usize> }

impl Memory {
    /// Знаки, которыми кончается фраза: после них чаще обычного стоит слово с
    /// редким двойником первого знака, то есть с заглавной буквы. Там, где
    /// двойников нет, фразу кончает перенос строки.
    pub fn enders(&self, rule: usize) -> HashSet<Id> {
        let edges = &self.rules[rule].edges;
        let first = |w: Id| if self.store.on(w, SIGN) { w } else { self.store.body(w)[0] };
        let mut n: HashMap<Id, u32> = HashMap::new();
        let mut stat: HashMap<Id, HashMap<Id, u32>> = HashMap::new();
        // Знак, к которому слово прилегает вплотную, открывает, а не кончает:
        // кавычка, скобка. (раз со словом вплотную, всего)
        let mut glued: HashMap<Id, (u32, u32)> = HashMap::new();
        for p in self.pieces.iter().filter(|p| p.rule as usize == rule) {
            // Последний знак перед словом, кроме самого разделителя.
            let (mut last, mut prev) = (None, NONE);
            for &x in &self.row[p.start as usize..(p.end as usize).min(p.start as usize + 1_000_000)] {
                if self.is_word_in(x, edges) {
                    glued.entry(prev).or_default().0 += 1;
                    for s in if self.store.on(x, SIGN) { vec![x] } else { self.store.body(x).to_vec() } { *n.entry(s).or_default() += 1 }
                    if let Some(e) = last { *stat.entry(e).or_default().entry(first(x)).or_default() += 1 }
                    last = None;
                } else {
                    glued.entry(x).or_default().1 += 1;
                    if edges.first() != Some(&x) || last.is_none() { last = Some(x) }
                }
                prev = x;
            }
        }
        let rare = |s: Id| self.twin.get(&s).and_then(|t| t.first()).is_some_and(|t| n.get(&s).copied().unwrap_or(0) * 2 < n.get(t).copied().unwrap_or(0));
        let mut out: HashSet<Id> = stat.iter().filter(|(e, f)| {
            let all: u32 = f.values().sum();
            let up: u32 = f.iter().filter(|x| rare(*x.0)).map(|x| x.1).sum();
            let open = glued.get(e).is_some_and(|g| g.0 * 2 > g.1) && **e != b'\n' as Id;
            Some(*e) != edges.first() && !open && all >= 20 && up * 2 > all
        }).map(|x| *x.0).collect();
        if out.is_empty() { out.insert(b'\n' as Id); }
        out
    }

    /// Фраза вокруг места `p`.
    fn line(&self, p: usize, ends: &HashSet<Id>) -> Option<Line> {
        let k = &self.pieces[self.piece_at(p as u32)];
        let (lo, hi) = (k.start as usize, k.end as usize);
        let edges = &self.rules[k.rule as usize].edges;
        let (mut a, mut b) = (p, p);
        let far = LONG * 4;
        while a > lo && !ends.contains(&self.row[a - 1]) { a -= 1; if p - a > far { return None } }
        while b < hi && !ends.contains(&self.row[b]) { b += 1; if b - p > far { return None } }
        while b < hi && !self.is_word_in(self.row[b], edges) && edges.first() != Some(&self.row[b]) && self.row[b] != b'\n' as Id { b += 1 }
        let words: Vec<usize> = (a..b).filter(|&i| self.is_word_in(self.row[i], edges)).collect();
        (words.len() >= SHORT && words.len() <= LONG).then(|| Line { from: words[0], to: b, words })
    }
    fn weigh(&self, w: Id) -> f64 { ((self.words as f64 + 1.0) / (self.count[w as usize] as f64 + 1.0)).log2() }
    /// Окончание: последняя часть, если слово делится.
    fn ending(&self, w: Id) -> Option<Id> { self.split.get(&w).filter(|s| s.len() > 1).and_then(|s| s.last().copied()) }

    /// Сходство соседей середины: ближние весят больше.
    fn alike(&self, a: impl Iterator<Item = usize>, b: impl Iterator<Item = usize>, ends: &HashMap<Id, f64>) -> f64 {
        a.zip(b).take(3).enumerate().map(|(d, (x, y))| {
            let (x, y) = (self.row[x], self.row[y]);
            let s = if x == y { self.weigh(x) } else {
                match (self.ending(x), self.ending(y)) { (Some(p), Some(q)) if p == q => ends.get(&p).copied().unwrap_or(0.0), _ => 0.0 }
            };
            s / (d + 1) as f64
        }).sum()
    }
    /// Насколько редко окончание: редкое совпало не случайно.
    fn endings(&self) -> HashMap<Id, f64> {
        let mut n: HashMap<Id, u64> = HashMap::new();
        for &w in self.split.keys() { if let Some(e) = self.ending(w) { *n.entry(e).or_default() += self.count[w as usize] as u64 } }
        n.into_iter().map(|(e, c)| (e, ((self.words as f64 + 1.0) / (c as f64 + 1.0)).log2())).collect()
    }
    fn spread(&self, id: Id, cap: usize) -> Vec<usize> {
        let all: Vec<u32> = self.at(id).take(200_000).collect();
        let step = (all.len() as f64 / cap as f64).max(1.0);
        (0..all.len().min(cap)).map(|i| all[(i as f64 * step) as usize] as usize).collect()
    }

    /// Фразы, которых не было, со словом `id`.
    pub fn phrases(&self, id: Id, top: usize) -> Vec<Spliced> { self.phrases_from(id, top, WEAK) }
    pub fn phrases_from(&self, id: Id, top: usize, weak: f64) -> Vec<Spliced> {
        if self.store.on(id, PHRASE) || !self.is_word(id) || self.at(id).next().is_none() { return vec![] }
        let rare = self.endings();
        let joint = JOINT * 2.0 * (self.words as f64 + 1.0).log2();
        let mut ends: HashMap<u32, HashSet<Id>> = HashMap::new();
        let mut near: HashMap<Id, Vec<usize>> = HashMap::new();
        let mut found: Vec<Spliced> = vec![];
        let mut line = |p: usize| { let r = self.pieces[self.piece_at(p as u32)].rule; let e = ends.entry(r).or_insert_with(|| self.enders(r as usize)); self.line(p, e) };
        for p in self.spread(id, PLACES) {
            let Some(a) = line(p) else { continue };
            let me = a.words.partition_point(|&w| w < p);
            for i in 1..a.words.len().saturating_sub(2) {
                let (x, y) = (a.words[i], a.words[i + 1]);
                // Слова середины стоят рядом, без запятой между ними.
                if y != x + 2 || self.weigh(self.row[x]) + self.weigh(self.row[y]) < joint { continue }
                let key = if self.count[self.row[x] as usize] <= self.count[self.row[y] as usize] { 0 } else { 2 };
                let list = near.entry(self.row[x + key]).or_insert_with(|| self.spread(self.row[x + key], PLACES)).clone();
                for q in list {
                    if q < key || q - key == x || self.row.get(q - key..q - key + 3) != Some(&self.row[x..x + 3]) { continue }
                    let Some(b) = line(q) else { continue };
                    let Ok(j) = b.words.binary_search(&(q - key)) else { continue };
                    // Середина растёт вправо, пока фразы идут вместе; влево
                    // она обязана начинаться здесь, иначе стык уже найден.
                    if j == 0 || self.row[a.words[i] - 1] == self.row[b.words[j] - 1] && self.row[a.words[i - 1]] == self.row[b.words[j - 1]] { continue }
                    let mut n = 2;
                    while i + n < a.words.len() && j + n < b.words.len()
                        && self.row[a.words[i + n - 1]..=a.words[i + n]] == self.row[b.words[j + n - 1]..=b.words[j + n]] { n += 1 }
                    if i + n >= a.words.len() || j + n >= b.words.len() { continue }
                    let s = self.alike((0..i).rev().map(|k| a.words[k]), (0..j).rev().map(|k| b.words[k]), &rare)
                        + self.alike(a.words[i + n..].iter().copied(), b.words[j + n..].iter().copied(), &rare);
                    if s < weak { continue }
                    // Спрошенное слово может стоять в любой из двух половин.
                    for (u, ui, v, vi) in [(&a, i, &b, j), (&b, j, &a, i)] {
                        let has = if std::ptr::eq(u, &a) { me < i + n } else { me >= i };
                        let len = ui + v.words.len() - vi;
                        if !has || !(SHORT..=LONG).contains(&len) { continue }
                        found.push(Spliced {
                            left: (u.from as u32, u.words[ui] as u32),
                            joint: (u.words[ui] as u32, u.words[ui + n - 1] as u32 + 1),
                            right: (v.words[vi + n - 1] as u32 + 1, v.to as u32),
                            score: s,
                        });
                    }
                }
            }
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score).then((a.left, a.right).cmp(&(b.left, b.right))));
        // Разнообразие: одно начало, один конец и одна середина по разу.
        let (mut heads, mut tails, mut joints) = (HashSet::new(), HashSet::new(), HashMap::<&[Id], u32>::new());
        let cut = |r: (u32, u32)| &self.row[r.0 as usize..r.1 as usize];
        found.retain(|s| {
            if heads.len() >= top || heads.contains(cut(s.left)) || tails.contains(cut(s.right)) || joints.get(cut(s.joint)).is_some_and(|&n| n >= 2) || self.was(s) { return false }
            heads.insert(cut(s.left)); tails.insert(cut(s.right)); *joints.entry(cut(s.joint)).or_default() += 1;
            true
        });
        found
    }
    /// Такая фраза уже есть в памяти: у середины есть место с тем же началом и концом.
    fn was(&self, s: &Spliced) -> bool {
        let all: Vec<Id> = [s.left, s.joint, s.right].iter().flat_map(|r| self.row[r.0 as usize..r.1 as usize].iter().copied()).collect();
        let Some((k, &w)) = all.iter().enumerate().filter(|x| *x.1 != NONE && self.is_word(*x.1)).min_by_key(|x| self.count[*x.1 as usize]) else { return true };
        self.at(w).any(|p| p as usize >= k && self.row[p as usize - k..].starts_with(&all))
    }
    pub fn spliced_text(&self, s: &Spliced) -> [String; 3] { [s.left, s.joint, s.right].map(|r| self.text(r.0, r.1)) }
}
