//! Искалка повторов. Паспорт:
//! кто: находит повторы любой длины за один проход;
//! принимает: ряд номеров, цену каждого звена в битах, занятые места;
//! отдаёт: повторы, которые окупаются, и места, где они стоят;
//! зовёт: -;
//! меняет: отметки занятых мест, которые ей передали;
//! не делает: не различает буквы, слова и фразы: для неё всё это номера;
//! при замене: после замены память перечитывается (`reread`).
//!
//! Повторы берутся из суффиксного массива, а не наращиванием пар. Вещь
//! окупается, если запись ряда вместе с её телом становится короче.

pub struct Found { pub at: Vec<u32>, pub len: u32, pub times: u32 }

/// Суффиксный массив (SA-IS), O(n).
pub fn suffix_array(s: &[u32], upper: usize) -> Vec<u32> {
    let n = s.len();
    if n == 0 { return vec![] }
    if n == 1 { return vec![0] }
    if n == 2 { return if s[0] < s[1] { vec![0, 1] } else { vec![1, 0] } }
    const E: u32 = u32::MAX;
    let mut ls = vec![false; n];
    for i in (0..n - 1).rev() { ls[i] = if s[i] == s[i + 1] { ls[i + 1] } else { s[i] < s[i + 1] } }
    let (mut sum_l, mut sum_s) = (vec![0u32; upper + 2], vec![0u32; upper + 2]);
    for i in 0..n { if !ls[i] { sum_s[s[i] as usize] += 1 } else { sum_l[s[i] as usize + 1] += 1 } }
    for i in 0..=upper { sum_s[i] += sum_l[i]; sum_l[i + 1] += sum_s[i] }
    let induce = |lms: &[u32]| -> Vec<u32> {
        let mut sa = vec![E; n];
        let mut buf = sum_s.clone();
        for &d in lms { if d as usize != n { let c = s[d as usize] as usize; sa[buf[c] as usize] = d; buf[c] += 1 } }
        buf.copy_from_slice(&sum_l);
        let c = s[n - 1] as usize;
        sa[buf[c] as usize] = n as u32 - 1;
        buf[c] += 1;
        for i in 0..n {
            let v = sa[i];
            if v != E && v >= 1 && !ls[v as usize - 1] {
                let c = s[v as usize - 1] as usize;
                sa[buf[c] as usize] = v - 1;
                buf[c] += 1;
            }
        }
        buf.copy_from_slice(&sum_l);
        for i in (0..n).rev() {
            let v = sa[i];
            if v != E && v >= 1 && ls[v as usize - 1] {
                let c = s[v as usize - 1] as usize + 1;
                buf[c] -= 1;
                sa[buf[c] as usize] = v - 1;
            }
        }
        sa
    };
    let mut map = vec![E; n + 1];
    let mut lms = vec![];
    for i in 1..n { if !ls[i - 1] && ls[i] { map[i] = lms.len() as u32; lms.push(i as u32) } }
    let m = lms.len();
    let sa = induce(&lms);
    if m == 0 { return sa }
    let sorted: Vec<u32> = sa.iter().copied().filter(|&v| v != E && map[v as usize] != E).collect();
    let mut rec = vec![0u32; m];
    let mut up = 0;
    rec[map[sorted[0] as usize] as usize] = 0;
    for i in 1..m {
        let (mut l, mut r) = (sorted[i - 1] as usize, sorted[i] as usize);
        let el = lms.get(map[l] as usize + 1).map_or(n, |&x| x as usize);
        let er = lms.get(map[r] as usize + 1).map_or(n, |&x| x as usize);
        let mut same = el - l == er - r;
        if same {
            while l < el && s[l] == s[r] { l += 1; r += 1 }
            if l == n || r == n || s[l] != s[r] { same = false }
        }
        if !same { up += 1 }
        rec[map[sorted[i] as usize] as usize] = up;
    }
    let rsa = suffix_array(&rec, up as usize);
    let again: Vec<u32> = rsa.iter().map(|&i| lms[i as usize]).collect();
    induce(&again)
}

pub struct Ask<'a> {
    pub row: &'a [u32],
    /// Цена звена в битах; NaN запрещает звено внутри повтора.
    pub cost: &'a [f32],
    /// Звено не может стоять с краю.
    pub weak: &'a dyn Fn(u32) -> bool,
    /// Повтор обязан встретиться не раньше этого места (новое в ряду).
    pub fresh: usize,
    pub max_len: usize,
    pub min_gain: f64,
    /// Отдать всех кандидатов, не деля между ними места: выберет вызывающий.
    pub all: bool,
}

/// `busy` помечает уже занятые места и пополняется найденным. Первое
/// появление вещи остаётся свободным: внутри тела ищутся вещи поменьше.
pub fn seek(a: &Ask, busy: &mut [bool]) -> Vec<Found> {
    let n = a.row.len();
    if n < 4 { return vec![] }
    let mut ids: Vec<u32> = a.row.to_vec();
    ids.sort_unstable();
    ids.dedup();
    // Запрещённые звенья получают разные номера и потому ни с чем не совпадают.
    let mut extra = ids.len() as u32;
    let s: Vec<u32> = a.row.iter().enumerate().map(|(i, v)| {
        if a.cost[i].is_nan() { extra += 1; extra - 1 } else { ids.binary_search(v).unwrap() as u32 }
    }).collect();
    let sa = suffix_array(&s, extra as usize);
    let mut rank = vec![0u32; n];
    for (i, &p) in sa.iter().enumerate() { rank[p as usize] = i as u32 }
    let mut lcp = vec![0u32; n + 1]; // lcp[i] между sa[i-1] и sa[i]
    let mut h = 0usize;
    for i in 0..n {
        let r = rank[i] as usize;
        if r == 0 { h = 0; continue }
        let j = sa[r - 1] as usize;
        while i + h < n && j + h < n && s[i + h] == s[j + h] { h += 1 }
        lcp[r] = h as u32;
        h = h.saturating_sub(1);
    }
    let mut pre = vec![0f64; n + 1];
    for i in 0..n { pre[i + 1] = pre[i] + if a.cost[i].is_nan() { 0.0 } else { a.cost[i] as f64 } }
    let bits = |k: usize| (n as f64 / k as f64).log2();
    let gain = |c: f64, k: usize| (k as f64 - 1.0) * c - (k as f64 + 1.0) * bits(k);
    // Обход интервалов LCP: каждый интервал это повтор и все его места.
    struct C { g: f64, p: u32, len: u32, lo: u32, hi: u32 }
    let mut cands: Vec<C> = vec![];
    let mut stack: Vec<(u32, u32, u32)> = vec![]; // (lcp, lo, самое позднее место)
    for i in 1..=n {
        let l = if i < n { lcp[i] } else { 0 };
        let mut lo = i as u32 - 1;
        let mut late = sa[i - 1];
        while let Some(&(tl, tlo, tlate)) = stack.last() {
            if tl <= l { break }
            stack.pop();
            late = late.max(tlate);
            lo = tlo;
            if let Some(t) = stack.last_mut() { t.2 = t.2.max(late) }
            let hi = i as u32;
            if (late as usize) + (tl as usize) <= a.fresh { continue }
            let mut p = sa[lo as usize] as usize;
            let mut e = p + (tl as usize).min(a.max_len);
            while p < e && (a.weak)(a.row[p]) { p += 1 }
            while e > p && (a.weak)(a.row[e - 1]) { e -= 1 }
            if e - p < 2 { continue }
            let g = gain(pre[e] - pre[p], (hi - lo) as usize);
            if g > a.min_gain { cands.push(C { g, p: p as u32, len: (e - p) as u32, lo, hi }) }
        }
        if stack.last().map_or(l > 0, |t| t.0 < l) { stack.push((l, lo, late)) }
        else if let Some(t) = stack.last_mut() { t.2 = t.2.max(late) }
    }
    cands.sort_by(|x, y| y.g.total_cmp(&x.g).then(x.p.cmp(&y.p)));
    if a.all { return cands.iter().map(|c| Found { at: vec![c.p], len: c.len, times: c.hi - c.lo }).collect() }
    let mut out = vec![];
    let mut at: Vec<u32> = vec![];
    for c in &cands {
        let shift = c.p - sa[c.lo as usize];
        let len = c.len as usize;
        at.clear();
        at.extend(sa[c.lo as usize..c.hi as usize].iter().map(|p| p + shift));
        at.sort_unstable();
        let mut end = 0;
        at.retain(|&p| {
            let p = p as usize;
            let free = p >= end && !busy[p] && !busy[p + len - 1];
            if free { end = p + len }
            free
        });
        if at.len() < 2 || gain(pre[c.p as usize + len] - pre[c.p as usize], at.len()) <= a.min_gain { continue }
        for &p in &at[1..] { busy[p as usize..p as usize + len].iter_mut().for_each(|b| *b = true) }
        out.push(Found { times: at.len() as u32, at: at.clone(), len: c.len });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suffix_array_matches_plain_sort() {
        let mut x = 7u32;
        for n in [3usize, 10, 100, 999] {
            for k in [2u32, 5, 50] {
                let s: Vec<u32> = (0..n).map(|_| { x = x.wrapping_mul(1103515245).wrapping_add(12345); (x >> 16) % k }).collect();
                let mut want: Vec<u32> = (0..n as u32).collect();
                want.sort_by(|&a, &b| s[a as usize..].cmp(&s[b as usize..]));
                assert_eq!(suffix_array(&s, k as usize), want);
            }
        }
    }
}
