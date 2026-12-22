//! Сборка вариантов. Паспорт:
//! кто: складывает из известных половин целое, которого ещё не было;
//! принимает: пары «начало, конец», увиденные в памяти;
//! отдаёт: недостающие пары, от самых ожидаемых к менее ожидаемым;
//! зовёт: -;
//! меняет: ничего;
//! не делает: не проверяет смысл; собранное в память не попадает;
//! при замене: перечитывать память не нужно; пороги `SURE` и `WEAK` проверяются замером `variants`.
//!
//! Начала и концы образуют таблицу. Если у начал, похожих набором концов,
//! есть ещё один конец, а у этого его нет, в таблице дыра: это и есть вариант.
//! Что служит половинами, модулю безразлично: основа и окончание слова или
//! два соседних слова.

use std::collections::{HashMap, HashSet};

/// Подобрано на одной книге, проверено на другой (SPEC.md, раздел 7).
pub const WORDS: Settings = Settings { min_heads: 5, max_tails: 60, damp: 0.7, prior: 20.0, keep: 60_000 };
pub const LINKS: Settings = Settings { min_heads: 5, max_tails: 200, damp: 0.7, prior: 20.0, keep: 60_000 };
/// Вес согласия: слово, которое получается несколькими разрезами, надёжнее.
pub const AGREE: f32 = 2.0;
/// Счёт, начиная с которого настоящими оказались четыре слова из пяти, и
/// счёт, ниже которого варианты вокруг слова не предлагаются.
pub const SURE: f32 = 1.0;
pub const WEAK: f32 = 0.0;
/// Самое короткое начало и самый длинный конец, в знаках.
pub const HEAD: usize = 3;
pub const TAIL: usize = 4;

pub struct Hole { pub head: u32, pub tail: u32, pub score: f32, pub because: u32 }

pub struct Settings {
    /// Сколько разных начал должен иметь конец, чтобы войти в таблицу.
    pub min_heads: u32,
    /// Начала с большим числом концов ничего не говорят о сходстве.
    pub max_tails: usize,
    /// Насколько слабее каждый следующий довод (0: доводы складываются).
    pub damp: f32,
    /// Вес ожидания, пока доводов мало.
    pub prior: f32,
    pub keep: usize,
}

/// `only`: собирать лишь для этих начал; учится таблица всё равно на всех.
pub fn holes(pairs: &[(u32, u32)], s: &Settings, only: Option<&HashSet<u32>>) -> Vec<Hole> { holes_at(pairs, s, only, None) }
/// `want`: отдавать лишь эти пустые места.
pub fn holes_at(pairs: &[(u32, u32)], s: &Settings, only: Option<&HashSet<u32>>, want: Option<&HashMap<(u32, u32), usize>>) -> Vec<Hole> {
    let mut p = pairs.to_vec();
    p.sort_unstable();
    p.dedup();
    let mut heads_of: HashMap<u32, u32> = HashMap::new();
    for x in &p { *heads_of.entry(x.1).or_default() += 1 }
    p.retain(|x| heads_of[&x.1] >= s.min_heads);
    let rows: Vec<&[(u32, u32)]> = p.chunk_by(|a, b| a.0 == b.0).filter(|r| r.len() >= 2 && r.len() <= s.max_tails).collect();
    let total = rows.len() as f32;
    if rows.is_empty() { return vec![] }
    let mut num: HashMap<u32, u32> = HashMap::new();
    for r in &rows { for x in *r { let n = num.len() as u32; num.entry(x.1).or_insert(n); } }
    let mut name = vec![0; num.len()];
    for (&t, &i) in &num { name[i as usize] = t }
    let mut n = vec![0f32; num.len()];
    // Какие концы встречаются у одних и тех же начал.
    let mut both: Vec<HashMap<u32, f32>> = vec![HashMap::new(); num.len()];
    for r in &rows {
        let ts: Vec<u32> = r.iter().map(|x| num[&x.1]).collect();
        for &a in &ts { n[a as usize] += 1.0; for &b in &ts { if a != b { *both[a as usize].entry(b).or_default() += 1.0 } } }
    }
    let mut out = vec![];
    let mut sum = vec![0f32; num.len()];
    let mut top = vec![(0f32, 0u32); num.len()];
    for r in &rows {
        if only.is_some_and(|o| !o.contains(&r[0].0)) { continue }
        let ts: Vec<u32> = r.iter().map(|x| num[&x.1]).collect();
        let mut seen: Vec<u32> = vec![];
        let base: f32 = ts.len() as f32;
        for &e in &ts {
            for (&t, &c) in &both[e as usize] {
                if sum[t as usize] == 0.0 { seen.push(t) }
                let pt = n[t as usize] / total;
                let gain = ((c + s.prior * pt) / (n[e as usize] + s.prior) / pt).ln();
                sum[t as usize] += if gain == 0.0 { 1e-9 } else { gain };
                if gain > top[t as usize].0 { top[t as usize] = (gain, e) }
            }
        }
        seen.sort_unstable();
        seen.dedup();
        for t in seen {
            let (g, why) = top[t as usize];
            // Молчание тоже довод: конец, которого рядом не бывает, тянет вниз.
            let quiet: f32 = ts.iter().filter(|&&e| !both[e as usize].contains_key(&t)).map(|&e| (s.prior / (n[e as usize] + s.prior)).ln()).sum();
            let score = (n[t as usize] / total).ln() + (sum[t as usize] + quiet) / base.powf(s.damp);
            if g > 0.0 && !ts.contains(&t) && want.is_none_or(|w| w.contains_key(&(r[0].0, name[t as usize]))) { out.push(Hole { head: r[0].0, tail: name[t as usize], score, because: name[why as usize] }) }
            sum[t as usize] = 0.0;
            top[t as usize] = (0.0, 0);
        }
        if out.len() > s.keep * 8 { cut(&mut out, s.keep) }
    }
    cut(&mut out, s.keep);
    out
}

fn cut(v: &mut Vec<Hole>, n: usize) {
    v.sort_by(|a, b| b.score.total_cmp(&a.score).then((a.head, a.tail).cmp(&(b.head, b.tail))));
    v.truncate(n);
}
