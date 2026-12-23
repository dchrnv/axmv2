//! Узоры. Паспорт:
//! кто: хранит найденные узоры и отвечает, где ещё есть такое же строение;
//! принимает: память; слово или фразу;
//! отдаёт: строения со счётом, места каждого, чем слово заменяли, тот же узор в других текстах;
//! зовёт: kinds, memory, seek_frames, store;
//! меняет: свой файл `frames.ax`; память не меняет;
//! не делает: не хранит слов узора: они лежат в памяти, здесь только места;
//! при замене: файл можно стереть, он соберётся заново по памяти.
//!
//! Строение хранится один раз, встреч у него сколько угодно. Встреча это
//! ссылка на строение, место, сдвиг и длины шагов, обычно меньше десяти
//! байтов; слова и их родители находятся по месту. Перечитывание памяти меняет
//! места, поэтому узоры кусков, которые изменились, ищутся заново.

use crate::kinds;
use crate::memory::{fnv, Error, Memory, Piece};
use crate::seek_frames::{seek, seek_from, Frame, Step};
use crate::store::{Id, NONE};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub const FILE: &str = "frames.ax";
const MAGIC: &[u8; 8] = b"AXFRAME1";
const BAD: Error = Error::Damaged("файл узоров: сотрите frames.ax, он соберётся заново");

#[derive(Clone, Default)]
struct Of { hash: u64, mark: u64, count: u32, body: Vec<u8> }
#[derive(Clone, Default)]
pub struct Frames { forms: Vec<String>, pieces: Vec<Of> }
/// Встреча узора: кусок, места обоих рядов в ряду памяти и шаги.
#[derive(Clone, Debug)]
pub struct Seen { pub piece: usize, pub form: u32, pub a: u32, pub b: u32, pub steps: Vec<Step> }

fn put(o: &mut Vec<u8>, mut x: u32) { while x >= 128 { o.push(x as u8 | 128); x >>= 7 } o.push(x as u8) }
fn get(b: &[u8], p: &mut usize) -> u32 { let (mut x, mut s) = (0u32, 0); while let Some(&c) = b.get(*p) { *p += 1; x |= ((c & 127) as u32).checked_shl(s).unwrap_or(0); s += 7; if c < 128 { break } } x }

/// Места слов куска.
fn words(m: &Memory, p: &Piece) -> Vec<u32> {
    let edges = &m.rules[p.rule as usize].edges;
    (p.start..p.end).filter(|&i| m.is_word_in(m.row[i as usize], edges)).collect()
}
/// Примета нарезки: если она прежняя, прежние и места.
fn mark(p: &Piece) -> u64 { (p.end - p.start) as u64 }

impl Frames {
    /// Всё ли прочитанное здесь учтено.
    pub fn fresh(&self, m: &Memory) -> bool { self.pieces.len() == m.pieces.len() && self.pieces.iter().zip(&m.pieces).all(|(o, p)| o.hash == p.hash && o.mark == mark(p)) }
    /// Дополнить: ищется только в новых и изменившихся кусках.
    pub fn grow(mut self, m: &Memory) -> Frames {
        let mut old: HashMap<(u64, u64), Of> = std::mem::take(&mut self.pieces).into_iter().map(|o| ((o.hash, o.mark), o)).collect();
        let mut num: HashMap<String, u32> = self.forms.iter().cloned().zip(0..).collect();
        for p in &m.pieces {
            if let Some(o) = old.remove(&(p.hash, mark(p))) { self.pieces.push(o); continue }
            let at = words(m, p);
            let row: Vec<Id> = at.iter().map(|&i| m.row[i as usize]).collect();
            let mut o = Of { hash: p.hash, mark: mark(p), ..Default::default() };
            let mut last = p.start;
            for f in seek(&row) {
                let form = f.form();
                let id = *num.entry(form).or_insert_with_key(|k| { self.forms.push(k.clone()); self.forms.len() as u32 - 1 });
                let (a, b) = (at[f.a as usize], at[f.b as usize]);
                for x in [id, b - last, b - a] { put(&mut o.body, x) }
                last = b;
                // Из строения известно, где длины не равны и где они ноль.
                for s in &f.steps { if s.a > 0 { o.body.push(s.a) } if !s.same && s.b > 0 { o.body.push(s.b) } }
                o.count += 1;
            }
            self.pieces.push(o);
        }
        self
    }
    /// Все встречи по порядку.
    pub fn each(&self, m: &Memory, mut f: impl FnMut(Seen)) {
        for (i, (o, p)) in self.pieces.iter().zip(&m.pieces).enumerate() {
            let (mut k, mut last) = (0, p.start);
            for _ in 0..o.count {
                let form = get(&o.body, &mut k);
                let b = last + get(&o.body, &mut k);
                let a = b - get(&o.body, &mut k).min(b);
                last = b;
                let mut byte = || { k += 1; o.body.get(k - 1).copied().unwrap_or(0) };
                let Some(text) = self.forms.get(form as usize) else { return };
                let steps = text.bytes().map(|c| match c {
                    b'=' => { let n = byte(); Step { same: true, a: n, b: n } }
                    b'+' => Step { same: false, a: 0, b: byte() },
                    b'-' => Step { same: false, a: byte(), b: 0 },
                    _ => Step { same: false, a: byte(), b: byte() },
                }).collect();
                f(Seen { piece: i, form, a, b, steps });
            }
        }
    }
    pub fn len(&self) -> usize { self.pieces.iter().map(|o| o.count as usize).sum() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn form(&self, i: u32) -> &str { &self.forms[i as usize] }

    // ---------- вопросы ----------

    /// Строения: сколько встреч и в каких кусках. Самые общие первыми.
    pub fn forms(&self, m: &Memory) -> Vec<(String, u32, Vec<usize>)> {
        let mut n: Vec<(u32, Vec<usize>)> = vec![(0, vec![]); self.forms.len()];
        self.each(m, |s| { let x = &mut n[s.form as usize]; x.0 += 1; if x.1.last() != Some(&s.piece) { x.1.push(s.piece) } });
        let mut v: Vec<_> = self.forms.iter().cloned().zip(n).map(|(f, (n, p))| (f, n, p)).filter(|x| x.1 > 0).collect();
        v.sort_by(|a, b| b.2.len().cmp(&a.2.len()).then(b.1.cmp(&a.1)).then(a.0.cmp(&b.0)));
        v
    }
    /// Чем заменяли это слово, стоявшее одно, и где.
    pub fn swaps(&self, m: &Memory, w: Id) -> Vec<(Id, Vec<Seen>)> {
        let mut o: BTreeMap<Id, Vec<Seen>> = BTreeMap::new();
        self.each(m, |s| for (x, y) in s.pairs(m) { if x == w || y == w { o.entry(if x == w { y } else { x }).or_default().push(s.clone()) } });
        let mut v: Vec<_> = o.into_iter().collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1.len()));
        v
    }
    /// Узор фразы и такой же в прочитанном: по одному месту из куска, сначала
    /// с самыми близкими длинами шагов. Концы рядов служат опорой замене.
    pub fn like(&self, m: &Memory, text: &str) -> Option<(Frame, Vec<String>, Vec<Seen>)> {
        let units = m.read(text.as_bytes());
        let said: Vec<String> = units.iter().filter(|u| !u.edge).map(|u| crate::show(&u.bytes)).collect();
        // Незнакомые слова получают свои номера; заглавная буква не отличает.
        let mut num: HashMap<String, u32> = HashMap::new();
        let row: Vec<u32> = said.iter().map(|w| { let n = num.len() as u32; *num.entry(w.to_lowercase()).or_insert(n) }).collect();
        let mut best: Option<Frame> = None;
        for k in 1..row.len() {
            if !row[..k].iter().any(|w| row[k..].contains(w)) { continue }
            let ends = [&[NONE - 1], &row[..k], &[NONE, NONE - 1], &row[k..], &[NONE]].concat();
            for f in seek_from(&ends, f32::MIN) {
                // Узор обязан охватить оба ряда от начала до конца.
                if f.a == 0 && f.b as usize == k + 2 && f.len() == (k + 2, row.len() - k + 2) && best.as_ref().is_none_or(|b| f.gain > b.gain) { best = Some(f) }
            }
        }
        let mut best = best?;
        best.b -= 2;
        let form = best.form();
        // Опора на край ряда видна в узоре как `=`, у которого слов может не быть.
        for i in [0, best.steps.len() - 1] { let s = &mut best.steps[i]; (s.a, s.b) = (s.a - 1, s.b - 1) }
        let mut near: BTreeMap<usize, (u32, Seen)> = BTreeMap::new();
        self.each(m, |s| {
            if self.form(s.form) != form { return }
            let far: u32 = s.steps.iter().zip(&best.steps).map(|(x, y)| x.a.abs_diff(y.a) as u32 + x.b.abs_diff(y.b) as u32).sum();
            if near.get(&s.piece).is_none_or(|n| far < n.0) { near.insert(s.piece, (far, s)); }
        });
        let mut v: Vec<_> = near.into_values().collect();
        v.sort_by_key(|x| x.0);
        Some((best, said, v.into_iter().map(|x| x.1).collect()))
    }

    // ---------- файл ----------

    pub fn save(&self, path: &Path) -> Result<(), Error> {
        let mut o = MAGIC.to_vec();
        let names = self.forms.join("\n");
        for x in [names.len(), self.pieces.len()] { o.extend((x as u32).to_le_bytes()) }
        o.extend(names.as_bytes());
        for p in &self.pieces { o.extend(p.hash.to_le_bytes()); o.extend(p.mark.to_le_bytes()); for x in [p.count, p.body.len() as u32] { o.extend(x.to_le_bytes()) } o.extend(&p.body) }
        o.extend(fnv(&o).to_le_bytes());
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, &o)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Option<Frames>, Error> {
        let b = match std::fs::read(path) { Ok(b) => b, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None), Err(e) => return Err(e.into()) };
        let (b, sum) = b.split_last_chunk::<8>().ok_or(BAD)?;
        if fnv(b) != u64::from_le_bytes(*sum) { return Err(BAD) }
        let mut b = b.strip_prefix(MAGIC).ok_or(BAD)?;
        let mut take = |n: usize| { let (x, r) = b.split_at_checked(n).ok_or(BAD)?; b = r; Ok::<_, Error>(x) };
        let u = |x: &[u8]| u32::from_le_bytes(x.try_into().unwrap()) as usize;
        let (n, k) = (u(take(4)?), u(take(4)?));
        let forms = std::str::from_utf8(take(n)?).map_err(|_| BAD)?.lines().map(String::from).collect();
        let mut pieces = vec![];
        for _ in 0..k {
            let long = |x: &[u8]| u64::from_le_bytes(x.try_into().unwrap());
            let (hash, mark, count, len) = (long(take(8)?), long(take(8)?), u(take(4)?) as u32, u(take(4)?));
            pieces.push(Of { hash, mark, count, body: take(len)?.to_vec() });
        }
        Ok(Some(Frames { forms, pieces }))
    }
    /// Узоры этой папки, дополненные до всего прочитанного.
    pub fn of(dir: &Path, m: &Memory) -> Result<Frames, Error> {
        let path = dir.join(FILE);
        let old = Self::load(&path).unwrap_or_else(|e| { eprintln!("{e}"); None }).unwrap_or_default();
        if old.fresh(m) { return Ok(old) }
        let new = old.grow(m);
        new.save(&path)?;
        Ok(new)
    }
}

impl Seen {
    /// Слова шага в обоих рядах: места первого слова и числа слов.
    fn walk(&self, m: &Memory) -> Vec<(bool, Vec<u32>, Vec<u32>)> {
        let p = &m.pieces[self.piece];
        let edges = &m.rules[p.rule as usize].edges;
        let next = |i: &mut u32, n: u8| { let mut v = vec![]; while v.len() < n as usize && *i < p.end { if m.is_word_in(m.row[*i as usize], edges) { v.push(*i) } *i += 1 } v };
        let (mut a, mut b) = (self.a, self.b);
        self.steps.iter().map(|s| (s.same, next(&mut a, s.a), next(&mut b, s.b))).collect()
    }
    /// Слова, заменившие друг друга один на один.
    pub fn pairs(&self, m: &Memory) -> Vec<(Id, Id)> { self.walk(m).into_iter().filter(|s| !s.0 && s.1.len() == 1 && s.2.len() == 1).map(|s| (m.row[s.1[0] as usize], m.row[s.2[0] as usize])).collect() }
    /// Оба ряда словами; то, что не повторилось, в скобках.
    pub fn text(&self, m: &Memory) -> [String; 2] {
        let w = self.walk(m);
        let side = |second: bool| w.iter().filter_map(|s| {
            let v = if second { &s.2 } else { &s.1 };
            let t = v.iter().map(|&i| m.store.text(m.row[i as usize])).collect::<Vec<_>>().join(" ");
            if s.0 { Some(t).filter(|t| !t.is_empty()) } else { Some(format!("[{t}]")) }
        }).collect::<Vec<_>>().join(" ");
        [side(false), side(true)]
    }
    /// Род потока: по нему видно, насколько узор чужой.
    pub fn kind(&self, m: &Memory) -> &'static str { kinds::title(m.rules[m.pieces[self.piece].rule as usize].kind) }
}
