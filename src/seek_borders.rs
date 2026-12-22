//! Искалка границ. Паспорт:
//! кто: находит знаки, которые разделяют и окружают слова;
//! принимает: ряд знаков;
//! отдаёт: набор граничных знаков или пусто, если границ нет;
//! зовёт: store;
//! меняет: ничего;
//! не делает: не режет на слова: это делает память по её ответу;
//! при замене: после замены память перечитывается (`reread`).
//!
//! 1. Разделитель: знак, через который прошлое не предсказывает будущее.
//!    Мера: min(H(слева), H(справа)) - I(слева; справа), умноженная на долю.
//! 2. Остальные границы: знак x граничный, если слова без него остаются
//!    словами, и рядом с ним стоят разные знаки, а не один и тот же.

use crate::store::Id;
use std::collections::{HashMap, HashSet};

fn entropy<'a>(it: impl Iterator<Item = &'a u32>, n: f64) -> f64 {
    it.map(|&c| { let p = c as f64 / n; -p * p.log2() }).sum()
}

/// Расхождение двух наборов соседей: 0 одинаковы, 1 ничего общего.
fn far(a: &HashMap<Id, u32>, b: &HashMap<Id, u32>) -> f64 {
    let (na, nb) = (a.values().sum::<u32>() as f64, b.values().sum::<u32>() as f64);
    let half = |a: &HashMap<Id, u32>, na: f64, b: &HashMap<Id, u32>, nb: f64| a.iter().map(|(k, &c)| {
        let (p, q) = (c as f64 / na, b.get(k).copied().unwrap_or(0) as f64 / nb);
        p / 2.0 * (2.0 * p / (p + q)).log2()
    }).sum::<f64>();
    half(a, na, b, nb) + half(b, nb, a, na)
}

pub fn separator(signs: &[Id]) -> Option<Id> {
    let mut u: Vec<Id> = signs.to_vec();
    u.dedup();
    if u.len() < 12 { return None }
    let mut count: HashMap<Id, u32> = HashMap::new();
    u.iter().for_each(|&s| *count.entry(s).or_default() += 1);
    let n = u.len() as f64;
    let mut trip: HashMap<Id, HashMap<(Id, Id), u32>> = HashMap::new();
    for w in u.windows(3) {
        if count[&w[1]] as f64 >= (n * 0.01).max(3.0) {
            *trip.entry(w[1]).or_default().entry((w[0], w[2])).or_default() += 1;
        }
    }
    let mut best: Vec<(f64, Id)> = trip.iter().map(|(&s, j)| {
        let m: u32 = j.values().sum();
        let (mut l, mut r) = (HashMap::<Id, u32>::new(), HashMap::<Id, u32>::new());
        for (&(a, b), &c) in j { *l.entry(a).or_default() += c; *r.entry(b).or_default() += c }
        let m = m as f64;
        let (hl, hr) = (entropy(l.values(), m), entropy(r.values(), m));
        let bias = (j.len() as f64 - l.len() as f64 - r.len() as f64 + 1.0) / (2.0 * m * std::f64::consts::LN_2);
        let mi = hl + hr - entropy(j.values(), m) - bias;
        ((hl.min(hr) - mi) * m / n, s)
    }).collect();
    best.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let second = best.get(1).map_or(0.0, |b| b.0).max(0.0);
    // На малом куске лидер обязан быть заметнее: оценка там грубая.
    let lead = 1.15 + 0.35 * (20_000.0 / n).min(1.0);
    best.first().filter(|b| b.0 > 0.02 && b.0 > lead * second).map(|b| b.1)
}

pub fn learn(signs: &[Id]) -> Vec<Id> {
    let Some(sep) = separator(signs) else { return vec![] };
    let mut edges: HashSet<Id> = HashSet::from([sep]);
    let mut unlike: HashSet<Id> = HashSet::new();
    for _ in 0..3 {
        let types: HashSet<&[Id]> = signs.split(|s| edges.contains(s)).filter(|w| !w.is_empty()).collect();
        // знак -> (проверено, слова устояли, соседи при удаче)
        let mut stat: HashMap<Id, (u32, u32, HashMap<Id, u32>)> = HashMap::new();
        for w in &types {
            if w.len() < 3 || w.len() > 400 { continue }
            for (k, &x) in w.iter().enumerate() {
                if w[..k].contains(&x) { continue }
                let rest: Vec<&[Id]> = w.split(|&s| s == x).filter(|q| !q.is_empty()).collect();
                if rest.iter().map(|q| q.len()).max().unwrap_or(0) < 2 { continue }
                let e = stat.entry(x).or_default();
                e.0 += 1;
                if rest.iter().all(|q| types.contains(q)) {
                    e.1 += 1;
                    let near = if k > 0 { w[k - 1] } else { *w.iter().find(|&&s| s != x).unwrap() };
                    *e.2.entry(near).or_default() += 1;
                }
            }
        }
        // Фон: как часто слова «устоят» случайно у обычного знака.
        let mut usual: Vec<f64> = stat.values().filter(|s| s.0 >= 20).map(|s| s.1 as f64 / (s.0 as f64 + 1.0)).collect();
        usual.sort_by(f64::total_cmp);
        let floor = (usual.get(usual.len() / 2).copied().unwrap_or(1.0) * 6.0).clamp(0.18, 0.5);
        let new: Vec<Id> = stat.iter().filter(|(_, (all, ok, near))| {
            *all >= 5 && *ok as f64 / (*all as f64 + 1.0) > floor && entropy(near.values(), *ok as f64) > 2.0
        }).map(|(&x, _)| x).collect();
        // Без этих знаков слова рассыпаются: границами они не станут и по родству.
        let half = usual.get(usual.len() / 2).map_or(0.0, |m| (m * 2.0).max(0.1));
        unlike = stat.iter().filter(|(_, s)| s.0 >= 20 && (s.1 as f64 / (s.0 as f64 + 1.0)) < half).map(|(&x, _)| x).collect();
        if new.is_empty() { break }
        edges.extend(new);
    }
    // Родня граничных: знаки с теми же соседями слева и справа (так цифры
    // попадают в одну группу целиком, а не через одну).
    let (mut l, mut r) = (HashMap::<Id, HashMap<Id, u32>>::new(), HashMap::<Id, HashMap<Id, u32>>::new());
    for w in signs.windows(2) {
        *r.entry(w[0]).or_default().entry(w[1]).or_default() += 1;
        *l.entry(w[1]).or_default().entry(w[0]).or_default() += 1;
    }
    let base: Vec<Id> = edges.iter().copied().collect();
    for (&y, ly) in &l {
        if edges.contains(&y) || unlike.contains(&y) || ly.values().sum::<u32>() < 20 { continue }
        if base.iter().any(|x| l.contains_key(x) && r.contains_key(x) && r.contains_key(&y) && far(ly, &l[x]) + far(&r[&y], &r[x]) < 0.4) { edges.insert(y); }
    }
    let mut v: Vec<Id> = edges.into_iter().filter(|&e| e != sep).collect();
    v.sort();
    v.insert(0, sep);
    v
}
