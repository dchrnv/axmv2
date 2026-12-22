//! Чутьё. Паспорт:
//! кто: бинарная нейросеть: по словам двух отрывков говорит, об одном ли они;
//! принимает: память, на текстах которой учится, и слова отрывка;
//! отдаёт: отпечаток отрывка из битов и близость двух отпечатков;
//! зовёт: kinds, memory, store;
//! меняет: свой файл `sense.ax`; память не меняет;
//! не делает: не отвечает на вопросы и не ставит цель; о непрочитанном судить не может;
//! при замене: проверка `--example goal`: верное продолжение на развилке обязано угадываться чаще, чем по одним общим словам.
//!
//! У каждого слова и каждой его части (от трёх знаков) есть отпечаток из
//! `BITS` битов и вес. Отпечаток отрывка это их взвешенное голосование. Учёба:
//! из книги берутся начало и продолжение, между ними пропуск; сеть обязана
//! узнать своё продолжение среди продолжений других мест той же книги. Часть
//! общих слов при этом прячется, чтобы судить приходилось не по ним.
//!
//! Отпечатки привязаны к содержимому, а не к номерам: перечитывание памяти их
//! не портит.

use crate::kinds;
use crate::memory::{fnv, fnv_of, Error, Memory, Unit};
use crate::store::Id;
use std::collections::HashMap;
use std::path::Path;

pub const BITS: usize = 512;
const WIDE: usize = BITS / 64;
/// Имя файла в папке памяти.
pub const FILE: &str = "sense.ax";
const MAGIC: &[u8; 8] = b"AXSENSE1";
/// Отрывок для учёбы, в словах: начало, пропуск, продолжение.
const HEAD: usize = 25;
const HOLE: usize = 10;
const SPAN: usize = 60;
/// Часть слова короче этого ничего не говорит о предмете.
const PART_SIGNS: usize = 3;
/// Столько слов нужно, чтобы на тексте стоило учиться.
const LEAST: usize = 2_000;
const BATCH: usize = 256;
/// Отрывков за круг, не больше.
const ROUND: usize = 120_000;
/// Отрывков за круг, к которым стремимся на малом тексте.
const DENSE: usize = 6_000;
const ROUNDS: usize = 10;
/// Доучивание: отпечатки уже есть.
const AGAIN: usize = 4;
const RATE: f32 = 0.01;
const HEAT: f32 = 0.15;
/// Доля признаков, спрятанных наугад, и доля спрятанных общих.
const DROP: f32 = 0.3;
const HIDE: f32 = 0.5;

pub type Print = [u64; WIDE];
type Res<T> = Result<T, Error>;

#[derive(Clone, Default)]
pub struct Sense {
    rows: HashMap<u64, u32>,
    signs: Vec<Print>,
    weight: Vec<f32>,
    /// Редкость признака: во сколько отрывков он не попадает, логарифм.
    rare: Vec<f32>,
    /// Тексты, на которых училось: адрес содержимого.
    pub learned: Vec<u64>,
    /// Всё, что лежало в памяти при последней учёбе.
    pub seen: Vec<u64>,
}

struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
    fn part(&mut self) -> f32 { (self.next() >> 40) as f32 / (1u64 << 24) as f32 }
    fn below(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize }
    fn mix<T>(&mut self, v: &mut [T]) { for i in (1..v.len()).rev() { v.swap(i, self.below(i + 1)) } }
}

/// Содержимое без различия двойников первого знака: «Вода» и «вода» это одно.
/// Берётся старшая запись, поэтому ответ не зависит от того, что прочитано.
pub fn plain(m: &Memory, id: Id) -> (Id, Vec<u8>) {
    let b = m.signs_of(id);
    let Some(&t) = m.twin.get(&b[0]).into_iter().flatten().max_by_key(|&&t| m.store.bytes(t)).filter(|&&t| m.store.bytes(t) > m.store.bytes(b[0])) else { return (id, m.store.bytes(id)) };
    let v = [&[t], &b[1..]].concat();
    (m.store.find(&v).unwrap_or(id), v.iter().flat_map(|&s| m.store.bytes(s)).collect())
}
/// Признаки слова: оно само и его части.
pub fn traits(m: &Memory, w: Id) -> Vec<u64> {
    let (w, b) = plain(m, w);
    let mut o = vec![fnv_of(&[b"w", &b])];
    for &p in m.split_of(w).unwrap_or(&[]) { if p != w && m.signs_of(p).len() >= PART_SIGNS { o.push(fnv_of(&[b"p", &plain(m, p).1])) } }
    o
}
/// Слова вопроса. Незнакомое заменяется ближайшей известной формой.
pub fn words_of(m: &Memory, units: &[Unit]) -> Vec<Id> {
    units.iter().filter(|u| !u.edge).filter_map(|u| u.id.filter(|&i| m.count[i as usize] > 0).or_else(|| m.forms(u).first().map(|f| f.0))).collect()
}
/// Тексты, на которых можно учиться: связная речь, а не список, код или байты.
fn fit(m: &Memory) -> Vec<(u64, Vec<Id>)> {
    m.pieces.iter().filter_map(|p| {
        let r = &m.rules[p.rule as usize];
        if r.edges.is_empty() || !matches!(r.kind, kinds::SELF | kinds::DENSE) { return None }
        let mut top = vec![];
        for &i in m.row[p.start as usize..p.end as usize].iter().take(4000) { m.store.write_bytes(i, &mut top) }
        if std::str::from_utf8(&top).map_or(true, |t| t.chars().any(|c| c.is_control() && !"\n\t\r\u{c}".contains(c))) { return None }
        let w: Vec<Id> = m.row[p.start as usize..p.end as usize].iter().copied().filter(|&i| m.is_word_in(i, &r.edges)).collect();
        (w.len() >= LEAST).then_some((p.hash, w))
    }).collect()
}

struct Text { off: Vec<u32>, v: Vec<u32>, n: usize }
impl Text {
    fn set(&self, a: usize, b: usize) -> Vec<u32> { let mut s = self.v[self.off[a] as usize..self.off[b] as usize].to_vec(); s.sort_unstable(); s.dedup(); s }
}
/// Отрывки пачкой: голоса, их знаки битами и длина.
struct Pack { z: Vec<f32>, bits: Vec<Print>, len: Vec<f32> }

fn bits(z: &[f32]) -> Print { std::array::from_fn(|k| z[k * 64..k * 64 + 64].iter().enumerate().fold(0, |a, (i, &x)| a | ((x >= 0.0) as u64) << i)) }
/// Совпавшие биты минус несовпавшие.
fn agree(a: &Print, b: &Print) -> i32 { BITS as i32 - 2 * a.iter().zip(b).map(|(x, y)| (x ^ y).count_ones() as i32).sum::<i32>() }
/// Знаки восьми голосов для каждого значения байта.
static FLIP: [[u32; 8]; 256] = {
    let mut t = [[0; 8]; 256];
    let mut i = 0;
    while i < 2048 { t[i / 8][i % 8] = ((i / 8 >> (i % 8) & 1 ^ 1) as u32) << 31; i += 1 }
    t
};
/// Прибавить к голосам отпечаток с весом.
fn vote(z: &mut [f32], p: &Print, w: f32) {
    let w = w.to_bits();
    for (z, p) in z.chunks_exact_mut(64).zip(p) {
        for (z, b) in z.chunks_exact_mut(8).zip(p.to_le_bytes()) { for (z, f) in z.iter_mut().zip(&FLIP[b as usize]) { *z += f32::from_bits(w ^ f) } }
    }
}
fn sign(x: f32) -> f32 { 1f32.copysign(x) }

/// Одинаковая работа на двух нитях: половина строк каждой.
fn halves<T: Send>(v: &mut [T], n: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let mid = (v.len() / n).div_ceil(2) * n;
    let (a, b) = v.split_at_mut(mid);
    std::thread::scope(|s| { let f = &f; s.spawn(move || f(0, a)); f(mid / n, b) });
}

impl Sense {
    pub fn len(&self) -> usize { self.weight.len() }
    pub fn is_empty(&self) -> bool { self.weight.is_empty() }

    /// Строка признака, если чутьё его встречало.
    pub fn row(&self, trait_: u64) -> Option<u32> { self.rows.get(&trait_).copied() }
    pub fn rare(&self, row: u32) -> f32 { self.rare[row as usize] }
    /// Отпечаток отрывка: признаки без повторов.
    pub fn print(&self, rows: &[u32]) -> Print {
        let mut z = [0f32; BITS];
        for &f in rows { vote(&mut z, &self.signs[f as usize], self.weight[f as usize]) }
        bits(&z)
    }
    /// Близость: у случайных отпечатков около нуля с разбросом около единицы.
    pub fn close(a: &Print, b: &Print) -> f32 { agree(a, b) as f32 / (BITS as f32).sqrt() }

    /// Прочитано ли что-нибудь после последней учёбы.
    pub fn stale(&self, m: &Memory) -> bool { m.pieces.iter().any(|p| !self.seen.contains(&p.hash)) }

    /// Учёба на всех связных текстах памяти. `share`: доля каждого текста с
    /// начала, остальное не показывается. Прежний опыт сохраняется.
    pub fn learn(&self, m: &Memory, share: f64, mut told: impl FnMut(usize, usize, f32)) -> Sense {
        let mut texts = fit(m);
        for t in &mut texts { t.1.truncate((t.1.len() as f64 * share) as usize) }
        texts.retain(|t| t.1.len() >= SPAN * 4);
        let mut new = Sense { learned: texts.iter().map(|t| t.0).collect(), seen: m.pieces.iter().map(|p| p.hash).collect(), ..Default::default() };
        // Признаки по номерам слов; встреченные один раз ничему не учат.
        let mut num: HashMap<u64, u32> = HashMap::new();
        let mut keys: Vec<u64> = vec![];
        let mut of: HashMap<Id, Vec<u32>> = HashMap::new();
        for w in texts.iter().flat_map(|t| &t.1) {
            of.entry(*w).or_insert_with(|| traits(m, *w).into_iter().map(|k| *num.entry(k).or_insert_with(|| { keys.push(k); keys.len() as u32 - 1 })).collect());
        }
        drop(num);
        let mut seen = vec![(0u32, u32::MAX); keys.len()];
        let mut blocks = 0u32;
        for (_, t) in &texts {
            for c in t.chunks(SPAN) { for w in c { for &f in &of[w] { let s = &mut seen[f as usize]; if s.1 != blocks { *s = (s.0 + 1, blocks) } } } blocks += 1 }
        }
        let mut to = vec![u32::MAX; keys.len()];
        for (f, &k) in keys.iter().enumerate() {
            if seen[f].0 < 2 { continue }
            to[f] = new.rare.len() as u32;
            new.rows.insert(k, to[f]);
            new.rare.push((((blocks + 1) as f32) / (seen[f].0 as f32 + 0.5)).ln().max(0.0));
        }
        let n = new.rare.len();
        let texts: Vec<Text> = texts.iter().map(|(_, t)| {
            let (mut off, mut v) = (vec![0], vec![]);
            for w in t { v.extend(of[w].iter().map(|&f| to[f as usize]).filter(|&f| f != u32::MAX)); off.push(v.len() as u32) }
            Text { off, v, n: t.len() }
        }).collect();
        drop((of, seen, to, keys));

        // Начало: прежние отпечатки, у новых признаков случайные.
        let mut r = Dice(88172645463325252);
        let mut e: Vec<f32> = (0..n * BITS).map(|_| (r.part() + r.part() + r.part() - 1.5) * 0.4).collect();
        let mut w: Vec<f32> = new.rare.iter().map(|x| (x.min(8.0) / 3.0).max(0.05).ln()).collect();
        for (k, &f) in &new.rows {
            let Some(&old) = self.rows.get(k) else { continue };
            for (i, x) in e[f as usize * BITS..][..BITS].iter_mut().enumerate() { *x = if self.signs[old as usize][i / 64] >> (i % 64) & 1 == 1 { 0.3 } else { -0.3 } }
            w[f as usize] = self.weight[old as usize].ln();
        }
        new.signs = e.chunks_exact(BITS).map(bits).collect();
        let (mut pace, mut pace_w) = (vec![0f32; n], vec![0f32; n]);
        let all: usize = texts.iter().map(|t| t.n).sum();
        // Малый текст проходится плотнее, иначе уроков слишком мало.
        let step = (all / ROUND).max((all / DENSE).clamp(1, 20));
        let rounds = if self.is_empty() { ROUNDS } else { AGAIN };
        for round in 0..rounds {
            let mut packs: Vec<(usize, Vec<usize>)> = vec![];
            for (i, t) in texts.iter().enumerate() {
                let mut at: Vec<usize> = (r.below(step)..t.n - SPAN).step_by(step).collect();
                r.mix(&mut at);
                packs.extend(at.chunks(BATCH).filter(|c| c.len() >= 32).map(|c| (i, c.to_vec())));
            }
            r.mix(&mut packs);
            let mut loss = 0.0;
            for (i, at) in &packs { loss += lesson(&texts[*i], at, &mut r, &mut e, &mut new.signs, &mut w, &mut pace, &mut pace_w) }
            told(round + 1, rounds, loss / packs.len().max(1) as f32);
        }
        new.weight = w.iter().map(|x| x.exp()).collect();
        new
    }

    // ---------- файл ----------

    pub fn save(&self, path: &Path) -> Res<()> {
        let mut o = MAGIC.to_vec();
        for x in [BITS as u32, self.len() as u32, self.learned.len() as u32, self.seen.len() as u32] { o.extend(x.to_le_bytes()) }
        for x in self.learned.iter().chain(&self.seen) { o.extend(x.to_le_bytes()) }
        let mut rows: Vec<(u64, u32)> = self.rows.iter().map(|x| (*x.0, *x.1)).collect();
        rows.sort_unstable_by_key(|x| x.1);
        for (k, f) in rows {
            o.extend(k.to_le_bytes());
            for x in [self.weight[f as usize], self.rare[f as usize]] { o.extend(x.to_le_bytes()) }
            for x in self.signs[f as usize] { o.extend(x.to_le_bytes()) }
        }
        o.extend(fnv(&o).to_le_bytes());
        let tmp = path.with_extension("tmp");
        let mut f = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut f, &o)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
    /// Пусто, если чутьё ещё не училось.
    pub fn load(path: &Path) -> Res<Option<Sense>> {
        let b = match std::fs::read(path) { Ok(b) => b, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None), Err(e) => return Err(e.into()) };
        const BAD: Error = Error::Damaged("файл чутья: выполните learn заново");
        let (b, sum) = b.split_last_chunk::<8>().ok_or(BAD)?;
        if fnv(b) != u64::from_le_bytes(*sum) || !b.starts_with(MAGIC) || b.len() < 24 { return Err(BAD) }
        let u = |p: usize| u32::from_le_bytes(b[p..p + 4].try_into().unwrap());
        let long = |p: usize| u64::from_le_bytes(b[p..p + 8].try_into().unwrap());
        let (n, t, k) = (u(12) as usize, u(16) as usize, u(20) as usize);
        let top = 24 + (t + k) * 8;
        let line = 16 + WIDE * 8;
        if u(8) as usize != BITS || b.len() != top + n * line { return Err(BAD) }
        let mut s = Sense { learned: (0..t).map(|i| long(24 + i * 8)).collect(), seen: (t..t + k).map(|i| long(24 + i * 8)).collect(), ..Default::default() };
        for i in 0..n {
            let p = top + i * line;
            s.rows.insert(long(p), i as u32);
            s.weight.push(f32::from_bits(u(p + 8)));
            s.rare.push(f32::from_bits(u(p + 12)));
            s.signs.push(std::array::from_fn(|k| long(p + 16 + k * 8)));
        }
        Ok(Some(s))
    }
}

/// Один урок: пачка мест одной книги. Каждое начало обязано узнать своё
/// продолжение среди чужих и наоборот. Возвращает потерю.
#[allow(clippy::too_many_arguments)]
fn lesson(t: &Text, at: &[usize], r: &mut Dice, e: &mut [f32], signs: &mut [Print], w: &mut [f32], pace: &mut [f32], pace_w: &mut [f32]) -> f32 {
    let k = at.len();
    let (mut xs, mut ys) = (vec![], vec![]);
    for &s in at {
        let mut x = t.set(s, s + HEAD);
        let mut y = t.set(s + HEAD + HOLE, s + SPAN);
        y.retain(|_| r.part() > DROP);
        x.retain(|f| r.part() > DROP && (y.binary_search(f).is_err() || r.part() > HIDE));
        xs.push(x);
        ys.push(y);
    }
    let pack = |ss: &[Vec<u32>]| {
        let mut p = Pack { z: vec![0.0; ss.len() * BITS], bits: vec![], len: vec![] };
        for (s, z) in ss.iter().zip(p.z.chunks_exact_mut(BITS)) {
            let mut q = 1e-3;
            for &f in s { let w = w[f as usize].exp(); q += w * w; vote(z, &signs[f as usize], w) }
            let q = q.sqrt();
            z.iter_mut().for_each(|x| *x /= q);
            p.bits.push(bits(z));
            p.len.push(q);
        }
        p
    };
    let (x, y) = std::thread::scope(|s| { let h = s.spawn(|| pack(&xs)); let y = pack(&ys); (h.join().unwrap(), y) });
    let scale = 1.0 / (BITS as f32 * HEAT);
    let mut near = vec![0f32; k * k];
    halves(&mut near, k, |from, v| for (i, l) in v.chunks_exact_mut(k).enumerate() { for (j, o) in l.iter_mut().enumerate() { *o = agree(&x.bits[from + i], &y.bits[j]) as f32 * scale } });
    // Ошибка: вероятность минус правда, по строкам и по столбцам.
    let mut g = vec![0f32; k * k];
    let mut loss = 0.0;
    for flip in [false, true] {
        let cell = |i: usize, j: usize| if flip { j * k + i } else { i * k + j };
        for i in 0..k {
            let top = (0..k).map(|j| near[cell(i, j)]).fold(f32::MIN, f32::max);
            let sum: f32 = (0..k).map(|j| (near[cell(i, j)] - top).exp()).sum();
            for j in 0..k { g[cell(i, j)] += (near[cell(i, j)] - top).exp() / sum - (i == j) as u8 as f32 }
            loss -= ((near[cell(i, i)] - top).exp() / sum).max(1e-9).ln() / (2 * k) as f32;
        }
    }
    // Что каждому отрывку следовало изменить в голосах.
    let back = |own: &Pack, other: &Pack, flip: bool| {
        let mut gz = vec![0f32; k * BITS];
        for (i, gi) in gz.chunks_exact_mut(BITS).enumerate() {
            for j in 0..k { let c = g[if flip { j * k + i } else { i * k + j }]; if c.abs() > 1e-5 { vote(gi, &other.bits[j], c) } }
            for (a, z) in gi.iter_mut().zip(&own.z[i * BITS..]) { *a = if z.abs() > 1.5 { 0.0 } else { *a / own.len[i] } }
        }
        gz
    };
    let (gx, gy) = std::thread::scope(|s| { let h = s.spawn(|| back(&x, &y, false)); let gy = back(&y, &x, true); (h.join().unwrap(), gy) });
    let mut by: Vec<(u32, u32)> = xs.iter().chain(&ys).enumerate().flat_map(|(i, s)| s.iter().map(move |&f| (f, i as u32))).collect();
    by.sort_unstable();
    let mut sum = [0f32; BITS];
    for group in by.chunk_by(|a, b| a.0 == b.0) {
        let f = group[0].0 as usize;
        sum.fill(0.0);
        for &(_, i) in group {
            let i = i as usize;
            let from = if i < k { &gx[i * BITS..][..BITS] } else { &gy[(i - k) * BITS..][..BITS] };
            for (a, b) in sum.iter_mut().zip(from) { *a += b }
        }
        let much = w[f].exp();
        let own = &mut e[f * BITS..][..BITS];
        let turn: f32 = much * sum.iter().zip(own.iter()).map(|(a, b)| a * sign(*b)).sum::<f32>();
        pace[f] = 0.98 * pace[f] + 0.02 * much * much * sum.iter().map(|x| x * x).sum::<f32>() / BITS as f32;
        let go = RATE * much / (pace[f].sqrt() + 1e-6);
        for (x, s) in own.iter_mut().zip(&sum) { *x = (*x - go * s).clamp(-1.0, 1.0) }
        pace_w[f] = 0.98 * pace_w[f] + 0.02 * turn * turn;
        w[f] = (w[f] - 0.2 * RATE * turn / (pace_w[f].sqrt() + 1e-6)).clamp(-4.0, 2.0);
        signs[f] = bits(own);
    }
    loss
}
