//! Память. Паспорт:
//! кто: собирает искалки и хранилище в одно целое;
//! принимает: куски любых данных (`ingest`), вопросы (`ask`), слова (`read`);
//! отдаёт: полки, связи, места в исходном тексте, меру нового, собранные слова;
//! зовёт: assemble, kinds, seek_borders, seek_parts, seek_repeats, seek_signs, store;
//! меняет: себя, и только при приёме куска; вопросы ничего не меняют;
//! не делает: не пишет на диск; собранное не запоминает; ничего не удаляет;
//! при замене: прочитанное обязано возвращаться байт в байт; проверка путём по корпусу.
//!
//! Ряд хранит прочитанное как номера вещей; из него кусок возвращается байт в
//! байт. Всё, что можно вывести из ряда и тел, на диск не пишется.

use crate::assemble::{self, holes};
use crate::kinds;
use crate::seek_borders;
use crate::seek_parts::{Parts, Stock, LONG};
use crate::seek_repeats::{seek, Ask};
use crate::seek_signs::{self, SignRule};
use crate::store::*;
use std::collections::{HashMap, HashSet};

/// Окно искалки повторов, в звеньях ряда: столько нового берётся за раз и
/// столько прошлого видно рядом с ним. Известные связки узнаются во всём ряду.
const WINDOW: usize = 2_000_000;
/// Искалке границ хватает этой доли большого куска, в знаках.
const SAMPLE: usize = 6_000_000;
/// На скольких словах учится искалка частей. Меньший кусок дополняется уже
/// известными словами с теми же границами.
const CLASS: usize = 30_000;
/// Когда собирают вокруг одного слова, половины ищутся во всех словах.
const CLASS_ASKED: usize = 300_000;
/// Самое длинное слово в сплошном письме, в знаках.
const DENSE_LONG: usize = 8;

#[derive(Clone, Default, Debug)]
pub struct Rule {
    pub signs: SignRule, pub edges: Vec<Id>, pub seen: Vec<Id>,
    /// Тип данных (`kinds`), по которому составлено правило.
    pub kind: u8,
    /// Сколько новых слов накопилось с последней учёбы.
    pub debt: u32,
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub name: String, pub start: u32, pub end: u32, pub bytes: u32,
    pub hash: u64, pub rule: u32, pub seen: u32, pub born: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Report { pub piece: usize, pub again: bool, pub born: [u32; 4], pub bytes: u32 }

#[derive(Debug, PartialEq)]
pub enum Error { Empty, Full { need: usize, limit: usize }, TooBig, Busy, Damaged(&'static str), Io(String) }
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Empty => write!(f, "пустой кусок"),
            Error::Full { need, limit } => write!(f, "не хватает памяти: нужно {need}, предел {limit}"),
            Error::TooBig => write!(f, "кусок слишком велик"),
            Error::Busy => write!(f, "эту память уже держит другая программа"),
            Error::Damaged(s) => write!(f, "файл повреждён: {s}"),
            Error::Io(s) => write!(f, "диск: {s}"),
        }
    }
}

#[derive(Clone)]
pub struct Memory {
    pub store: Store,
    pub row: Vec<Id>,
    pub busy: Vec<bool>,
    pub pieces: Vec<Piece>,
    pub rules: Vec<Rule>,
    pub split: HashMap<Id, Vec<Id>>,
    pub count: Vec<u32>,
    last: Vec<u32>,
    back: Vec<u32>,
    pub words: u32,
    parts: Parts,
    stock: Stock,
    dense: Stock,
    dense_model: Parts,
    family: HashMap<Id, Vec<Id>>,
    by_head: HashMap<[Id; 3], Vec<Id>>,
    pub twin: HashMap<Id, Vec<Id>>,
    pub limit: usize,
}

pub struct Unit { pub bytes: Vec<u8>, pub id: Option<Id>, pub edge: bool }
/// Собранное слово: в прочитанном его не было.
#[derive(Clone, Debug)]
pub struct Variant { pub bytes: Vec<u8>, pub head: Vec<u8>, pub tail: Vec<u8>, pub like: Vec<u8>, pub score: f32 }
pub struct Place { pub piece: usize, pub at: u32, pub from: u32, pub to: u32, pub score: f64 }

pub fn fnv(b: &[u8]) -> u64 { b.iter().fold(0xcbf29ce484222325, |h, &x| (h ^ x as u64).wrapping_mul(0x100000001b3)) }

impl Default for Memory { fn default() -> Self { Self::new() } }

/// Слова, разрезанные всеми способами на начало и конец.
struct Table<'a> { num: HashMap<&'a [Id], u32>, half: Vec<&'a [Id]>, pairs: Vec<(u32, u32)> }
impl<'a> Table<'a> {
    fn new(words: impl Iterator<Item = &'a [Id]>) -> Self {
        let mut t = Table { num: HashMap::new(), half: vec![], pairs: vec![] };
        for w in words {
            for k in assemble::HEAD..=w.len() {
                if w.len() - k > assemble::TAIL { continue }
                let mut id = |x| *t.num.entry(x).or_insert_with(|| { t.half.push(x); t.half.len() as u32 - 1 });
                let pair = (id(&w[..k]), id(&w[k..]));
                t.pairs.push(pair);
            }
        }
        t
    }
}

impl Memory {
    pub fn new() -> Self {
        Memory {
            store: Store::new(), row: vec![], busy: vec![], pieces: vec![], rules: vec![], split: HashMap::new(),
            count: vec![0; 256], last: vec![NONE; 256], back: vec![], words: 0, parts: Parts::default(), stock: Stock::new(), dense: Stock::new(), dense_model: Parts::default(),
            family: HashMap::new(), by_head: HashMap::new(), twin: HashMap::new(), limit: usize::MAX,
        }
    }

    // ---------- приём ----------

    /// Принять кусок. Все проверки стоят до первой записи: кусок либо принят
    /// целиком, либо не оставляет следа. Точный повтор ничего не рождает.
    pub fn ingest(&mut self, name: &str, bytes: &[u8]) -> Result<Report, Error> { self.ingest_as(name, bytes, None) }

    /// То же, но тип данных назван человеком, а не определён по содержимому.
    pub fn ingest_as(&mut self, name: &str, bytes: &[u8], kind: Option<u8>) -> Result<Report, Error> {
        if bytes.is_empty() { return Err(Error::Empty) }
        if bytes.len() > 1 << 28 { return Err(Error::TooBig) }
        let hash = fnv(bytes);
        if let Some(i) = self.pieces.iter().position(|p| p.hash == hash && p.bytes as usize == bytes.len() && self.piece_bytes(p) == bytes) {
            self.pieces[i].seen += 1;
            return Ok(Report { piece: i, again: true, bytes: bytes.len() as u32, ..Default::default() });
        }
        let need = self.ram() + bytes.len() * 24;
        if need > self.limit { return Err(Error::Full { need, limit: self.limit }) }

        let before = self.store.len();
        // Полка знаков.
        let sr = seek_signs::learn(bytes);
        let mut signs = Vec::with_capacity(bytes.len());
        let mut tmp: Vec<Id> = vec![];
        let kind = kind.unwrap_or_else(|| kinds::detect(bytes));
        seek_signs::cut(bytes, &sr, kind == kinds::JSON, |u| {
            tmp.clear();
            tmp.extend(u.iter().map(|&b| b as Id));
            signs.push(self.store.intern(&tmp, SIGN).0);
        });
        // Границы и слова.
        let ri = self.choose_rule(sr, &signs, kind);
        let edges: HashSet<Id> = self.rules[ri].edges.iter().copied().collect();
        let start = self.row.len();
        // Сплошное письмо сначала режется на слова: пробелов в нём нет.
        let dense = (kind == kinds::DENSE).then(|| {
            let mut runs: Vec<Vec<Id>> = signs.split(|s| edges.contains(s)).filter(|r| !r.is_empty()).map(|r| r.to_vec()).collect();
            runs.sort();
            runs.dedup();
            Parts::learn(&runs, &self.dense, true, DENSE_LONG)
        });
        let mut i = 0;
        while i < signs.len() {
            let mut j = i + 1;
            if edges.is_empty() {
                let (id, _) = self.store.intern(&signs[i..j], SIGN);
                self.push(id);
            } else if edges.contains(&signs[i]) {
                while j < signs.len() && signs[j] == signs[i] { j += 1 }
                let (id, _) = self.store.intern(&signs[i..j], GAP);
                self.push(id);
            } else {
                while j < signs.len() && !edges.contains(&signs[j]) { j += 1 }
                match &dense {
                    Some(m) => for w in m.split(&signs[i..j]) {
                        let (id, _) = self.store.intern(&w, WORD);
                        self.push(id);
                        *self.dense.entry(w).or_default() += 1;
                    },
                    None => { let (id, _) = self.store.intern(&signs[i..j], WORD); self.push(id) }
                }
            }
            i = j;
        }
        if dense.is_some() { self.dense_model = Parts::of(&self.dense, true, DENSE_LONG) }
        drop(signs);
        self.push(NONE);
        let end = self.row.len() - 1;
        self.words = self.row.iter().filter(|&&x| self.is_word(x)).count() as u32;

        // Две искалки независимы и работают одновременно. Искалка повторов идёт
        // по новому окнами, поэтому её цена зависит от куска, а не от всей памяти.
        let types = self.types();
        let words = !edges.is_empty() && dense.is_none();
        let (class, fresh) = if words { self.class(start, end, ri, CLASS) } else { (vec![], 0) };
        self.rules[ri].debt += fresh;
        let relearn = words && fresh > 0 && self.rules[ri].debt as usize * 10 >= class.len();
        if relearn {
            self.rules[ri].debt = 0;
            // Прежний разбор этих слов не должен голосовать сам за себя.
            for w in &class { if let Some(old) = self.split.remove(w) { self.count_split(&old, false) } }
        }
        let mut a = start;
        let mut parts = None;
        while a < end {
            let b = (a + WINDOW).min(end);
            self.mark_known(a, b);
            let lo = a.saturating_sub(WINDOW);
            let mut busy = self.busy[lo..b].to_vec();
            let this = &*self;
            let run_parts = || (relearn && a == start).then(|| {
                let ws: Vec<Vec<Id>> = class.iter().map(|&w| this.signs_of(w)).collect();
                Parts::learn(&ws, &this.stock, false, LONG)
            });
            let mut run_phrases = || {
                let row = &this.row[lo..b];
                let n = this.row.len() as f32;
                let cost: Vec<f32> = row.iter().map(|&x| if x == NONE { f32::NAN } else { (n / this.count[x as usize] as f32).log2() }).collect();
                let weak = |x: Id| x != NONE && this.store.on(x, GAP) && !this.store.on(x, WORD);
                seek(&Ask { row, cost: &cost, weak: &weak, fresh: a - lo, max_len: usize::MAX, min_gain: 6.0, all: false }, &mut busy)
            };
            #[cfg(not(target_arch = "wasm32"))]
            let (p, phrases) = std::thread::scope(|s| { let h = s.spawn(run_parts); let p = run_phrases(); (h.join().unwrap(), p) });
            #[cfg(target_arch = "wasm32")]
            let (p, phrases) = (run_parts(), run_phrases());
            parts = parts.or(p);
            self.busy[lo..b].copy_from_slice(&busy);
            for f in &phrases {
                let a = lo + f.at[0] as usize;
                let body = self.row[a..a + f.len as usize].to_vec();
                let shelf = if body.iter().all(|&x| self.store.on(x, SIGN)) && edges.is_empty() { WORD } else { PHRASE };
                let (id, _) = self.store.intern(&body, shelf);
                self.grow_counts();
                if shelf == PHRASE || self.count[id as usize] == 0 { self.count[id as usize] += f.at.len() as u32 }
                self.note_head(id);
            }
            a = b;
        }
        if words {
            if let Some(p) = parts { self.parts = p }
            self.split_words(&class);
            self.parts = Parts::of(&self.stock, false, LONG);
        }
        if kind != kinds::SELF { self.store.shelf[before..].iter_mut().for_each(|s| *s |= HINT) }
        self.grow_counts();
        self.find_twins(&types);
        let mut born = [0u32; 4];
        for id in before..self.store.len() {
            let s = self.store.shelf[id];
            let k = if s & PHRASE != 0 { 3 } else if s & WORD != 0 { 2 } else if s & PART != 0 { 1 } else if s & SIGN != 0 { 0 } else { continue };
            born[k] += 1;
        }
        self.pieces.push(Piece { name: name.into(), start: start as u32, end: end as u32, bytes: bytes.len() as u32,
            hash, rule: ri as u32, seen: 1, born: (self.store.len() - before) as u32 });
        Ok(Report { piece: self.pieces.len() - 1, again: false, born, bytes: bytes.len() as u32 })
    }

    fn push(&mut self, id: Id) {
        self.grow_counts();
        let p = self.row.len() as u32;
        self.row.push(id);
        self.busy.push(id == NONE);
        if id == NONE { self.back.push(NONE); return }
        self.back.push(self.last[id as usize]);
        self.last[id as usize] = p;
        self.count[id as usize] += 1;
    }
    fn grow_counts(&mut self) { self.count.resize(self.store.len(), 0); self.last.resize(self.store.len(), NONE) }

    /// Мало знаков для собственного правила: берётся правило из опыта, если
    /// оно знакомо с этими знаками. Иначе искалка границ работает на куске.
    fn choose_rule(&mut self, sr: SignRule, signs: &[Id], kind: u8) -> usize {
        let near = self.near_rule(&sr, signs, kind);
        if signs.len() < 60_000 { if let Some((i, c)) = near { if c > 0.9 { return i } } }
        let mut edges = if matches!(kind, kinds::DENSE | kinds::LIST) { vec![] } else { seek_borders::learn(&signs[..signs.len().min(SAMPLE)]) };
        let mut met = vec![false; self.store.len()];
        signs.iter().for_each(|&s| met[s as usize] = true);
        let seen: Vec<Id> = (0..met.len() as Id).filter(|&i| met[i as usize]).collect();
        let mut known: Vec<Vec<u8>> = kinds::borders(kind).chars().map(|c| c.to_string().into_bytes()).collect();
        if kind == kinds::JSON { known.extend(kinds::escaped_borders().map(|b| b.to_vec())) }
        for b in known {
            let b: Vec<Id> = b.iter().map(|&b| b as Id).collect();
            if let Some(id) = self.store.find(&b) { if met.get(id as usize) == Some(&true) && !edges.contains(&id) { edges.push(id) } }
        }
        self.rules.push(Rule { signs: sr, edges, seen, kind, debt: 0 });
        self.rules.len() - 1
    }
    fn near_rule(&self, sr: &SignRule, signs: &[Id], kind: u8) -> Option<(usize, f64)> {
        let multi = signs.iter().any(|&s| s >= 128);
        self.rules.iter().enumerate().filter(|(_, r)| r.kind == kind && (!multi || r.signs[2..5].iter().zip(&sr[2..5]).any(|(a, b)| a == b && *a > 1) || r.signs == *sr))
            .map(|(i, r)| (i, signs.iter().filter(|s| r.seen.binary_search(s).is_ok()).count() as f64 / signs.len().max(1) as f64
                + r.seen.len().min(500) as f64 * 1e-6))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }
    fn types(&self) -> Vec<Id> {
        (0..self.store.len() as Id).filter(|&i| self.count.get(i as usize).is_some_and(|&c| c > 0) && self.store.on(i, WORD) && self.is_word(i)).collect()
    }
    /// Слово, чьё тело сложено прямо из знаков.
    pub fn signs_of(&self, id: Id) -> Vec<Id> { if self.store.on(id, SIGN) { vec![id] } else { self.store.body(id).to_vec() } }
    /// Слово ли это в куске с таким правилом. Полка общая на всю память: точка,
    /// которая в одном тексте граница, в другом бывает словом.
    pub fn is_word_in(&self, id: Id, edges: &[Id]) -> bool {
        self.is_word(id) && !if self.store.on(id, SIGN) { edges.contains(&id) } else { self.store.on(id, GAP) && self.store.body(id).iter().all(|s| edges.contains(s)) }
    }
    pub fn is_word(&self, id: Id) -> bool { id != NONE && (self.store.on(id, WORD) || !self.store.on(id, GAP)) }

    /// Слова нового куска и, если их мало, недавние слова с теми же границами.
    fn class(&self, start: usize, end: usize, ri: usize, cap: usize) -> (Vec<Id>, u32) {
        let mut have = HashSet::new();
        let mut out = vec![];
        let fits = |w: Id| w != NONE && self.store.on(w, WORD) && !self.store.on(w, SIGN) && self.store.body(w).len() <= 200
            && self.store.body(w).iter().all(|&s| self.store.on(s, SIGN));
        for &w in &self.row[start..end] { if fits(w) && have.insert(w) { out.push(w) } }
        let fresh = out.iter().filter(|w| !self.split.contains_key(w)).count() as u32;
        let mine = &self.rules[ri];
        'all: for p in self.pieces.iter().rev() {
            let r = &self.rules[p.rule as usize];
            if !kinds::akin(r.kind, mine.kind) || r.signs != mine.signs || r.edges.first() != mine.edges.first() { continue }
            if out.len() >= cap { break 'all }
            let new: Vec<Id> = self.row[p.start as usize..p.end as usize].iter().copied().filter(|&w| fits(w) && have.insert(w)).collect();
            // Кусок, который не входит целиком, берётся равномерно: в словаре
            // первые слова это одна буква, а не весь язык.
            let room = cap - out.len();
            if new.len() <= room { out.extend(new) } else { out.extend((0..room).map(|i| new[i * new.len() / room])) }
        }
        (out, fresh)
    }
    fn count_split(&mut self, parts: &[Id], add: bool) {
        for &p in parts {
            let k = self.signs_of(p);
            if add { *self.stock.entry(k).or_default() += 1 } else if let Some(c) = self.stock.get_mut(&k) { *c -= 1; if *c == 0 { self.stock.remove(&k); } }
        }
    }

    fn split_words(&mut self, types: &[Id]) {
        for &w in types {
            if self.split.contains_key(&w) || self.store.on(w, SIGN) || self.store.body(w).len() > 200 { continue }
            let body = self.store.body(w).to_vec();
            if !body.iter().all(|&s| self.store.on(s, SIGN)) { continue }
            let ids: Vec<Id> = self.parts.split(&body).iter().map(|q| self.store.intern(q, PART).0).collect();
            self.count_split(&ids, true);
            self.split.insert(w, ids);
        }
        self.family.clear();
        let mut ws: Vec<Id> = self.split.keys().copied().collect();
        ws.sort_unstable();
        for w in ws { if let Some(s) = self.stem(&self.split[&w]) { self.family.entry(s).or_default().push(w) } }
    }
    fn len_signs(&self, id: Id) -> usize { if self.store.on(id, SIGN) { 1 } else { self.store.body(id).len() } }
    /// Основа: самая длинная часть, если она занимает не меньше половины слова.
    fn stem(&self, split: &[Id]) -> Option<Id> {
        let all: usize = split.iter().map(|&p| self.len_signs(p)).sum();
        let s = *split.iter().max_by_key(|&&p| self.len_signs(p))?;
        let l = self.len_signs(s);
        (l >= 3 && l * 2 >= all).then_some(s)
    }
    fn head(body: &[Id]) -> [Id; 3] { [body[0], body[1], body.get(2).copied().unwrap_or(NONE)] }
    fn note_head(&mut self, id: Id) {
        let v = self.by_head.entry(Self::head(self.store.body(id))).or_default();
        if !v.contains(&id) { v.push(id) }
    }
    /// Самая длинная известная связка, стоящая в этом месте ряда.
    pub fn known_at(&self, row: &[Id], p: usize) -> Option<Id> {
        if p + 1 >= row.len() || row[p] == NONE { return None }
        let mut best: Option<Id> = None;
        for k in [row.get(p + 2).copied().unwrap_or(NONE), NONE] {
            for &c in self.by_head.get(&[row[p], row[p + 1], k]).into_iter().flatten() {
                if row[p..].starts_with(self.store.body(c)) && best.map_or(true, |b| self.store.body(b).len() < self.store.body(c).len()) { best = Some(c) }
            }
        }
        best
    }
    /// Сначала узнаётся старое, новое ищется только в том, что осталось.
    fn mark_known(&mut self, a: usize, b: usize) {
        let mut p = a;
        while p < b {
            if let Some(id) = self.known_at(&self.row[..b], p) {
                let n = self.store.body(id).len();
                self.busy[p..p + n].iter_mut().for_each(|x| *x = true);
                self.count[id as usize] += 1;
                p += n;
            } else { p += 1 }
        }
    }
    /// Знаки-двойники: слова живут и с одним, и с другим первым знаком.
    /// Так находятся заглавные и строчные буквы.
    fn find_twins(&mut self, types: &[Id]) {
        let mut by_rest: HashMap<&[Id], Vec<Id>> = HashMap::new();
        let mut total: HashMap<Id, u32> = HashMap::new();
        for &w in types {
            if self.store.on(w, SIGN) { continue }
            let b = self.store.body(w);
            if b.len() >= 4 { by_rest.entry(&b[1..]).or_default().push(b[0]); *total.entry(b[0]).or_default() += 1 }
        }
        let mut pair: HashMap<(Id, Id), u32> = HashMap::new();
        for v in by_rest.values() { for &a in v { for &b in v { if a != b { *pair.entry((a, b)).or_default() += 1 } } } }
        self.twin.clear();
        let mut list: Vec<(f64, Id, Id)> = pair.iter().filter(|x| *x.1 >= 5)
            .map(|(&(a, b), &k)| (k as f64 / total[&a].min(total[&b]) as f64, a, b)).filter(|x| x.0 > 0.25).collect();
        list.sort_by(|x, y| y.0.total_cmp(&x.0).then((x.1, x.2).cmp(&(y.1, y.2))));
        for (r, a, b) in list {
            let v = self.twin.entry(a).or_default();
            if v.contains(&b) { continue }
            // Второй двойник принимается, только если он почти так же близок.
            if v.is_empty() || (v.len() < 3 && r > 0.4) { v.push(b) } else { continue }
            let back = self.twin.entry(b).or_default();
            if back.len() < 3 && !back.contains(&a) { back.push(a) }
        }
    }

    /// Перечитать всё прочитанное заново: так старая память получает нарезку
    /// нового движка. Исходные файлы не нужны, куски возвращаются из ряда.
    pub fn reread(&self) -> Result<Memory, Error> {
        let mut m = Memory::new();
        m.limit = self.limit;
        for p in &self.pieces {
            let r = m.ingest(&p.name, &self.piece_bytes(p))?;
            m.pieces[r.piece].seen = p.seen;
        }
        Ok(m)
    }

    // ---------- возврат ----------

    pub fn piece_bytes(&self, p: &Piece) -> Vec<u8> {
        let mut v = Vec::with_capacity(p.bytes as usize);
        self.row[p.start as usize..p.end as usize].iter().for_each(|&x| self.store.write_bytes(x, &mut v));
        v
    }
    pub fn piece_at(&self, pos: u32) -> usize { self.pieces.partition_point(|p| p.end < pos) }
    pub fn text(&self, a: u32, b: u32) -> String {
        let mut v = vec![];
        self.row[a as usize..b as usize].iter().filter(|&&x| x != NONE).for_each(|&x| self.store.write_bytes(x, &mut v));
        let t = crate::show(&v);
        let json = self.pieces.get(self.piece_at(a)).is_some_and(|p| self.rules[p.rule as usize].kind == kinds::JSON);
        if json { kinds::unwrap(&t) } else { t }
    }
    /// Стоит ли вещь в ряду сама. У связки есть счёт, но в ряду лежат её звенья.
    fn in_row(&self, id: Id) -> bool { self.last[id as usize] != NONE }
    /// Все места вещи в ряду, от поздних к ранним.
    pub fn at(&self, id: Id) -> impl Iterator<Item = u32> + '_ {
        let mut p = self.last.get(id as usize).copied().unwrap_or(NONE);
        std::iter::from_fn(move || { if p == NONE { return None } let r = p; p = self.back[p as usize]; Some(r) })
    }
    /// Места связки: проверяются места её самого редкого звена.
    pub fn at_any(&self, id: Id, cap: usize) -> Vec<u32> {
        if !self.store.on(id, PHRASE) || id < 256 { return self.at(id).take(cap).collect() }
        self.at_row(self.store.body(id), cap)
    }
    /// Места, где звенья стоят подряд именно в таком порядке.
    fn at_row(&self, b: &[Id], cap: usize) -> Vec<u32> {
        let Some((k, &rare)) = b.iter().enumerate().min_by_key(|(_, &x)| self.count[x as usize]) else { return vec![] };
        self.at(rare).filter(|&p| p as usize >= k && self.row[p as usize - k..].starts_with(b)).map(|p| p - k as u32).take(cap).collect()
    }
    pub fn next_word(&self, p: usize) -> Option<Id> { self.next_at(p).map(|p| self.row[p]) }
    pub fn prev_word(&self, p: usize) -> Option<Id> { self.prev_at(p).map(|p| self.row[p]) }
    /// Место следующего слова того же куска, если оно близко.
    fn next_at(&self, mut p: usize) -> Option<usize> {
        let edges = &self.rules[self.pieces.get(self.piece_at(p as u32))?.rule as usize].edges;
        for _ in 0..4 { p += 1; let x = *self.row.get(p)?; if x == NONE { return None } if self.is_word_in(x, edges) { return Some(p) } }
        None
    }
    fn prev_at(&self, mut p: usize) -> Option<usize> {
        let edges = &self.rules[self.pieces.get(self.piece_at(p as u32))?.rule as usize].edges;
        for _ in 0..4 { if p == 0 { return None } p -= 1; let x = self.row[p]; if x == NONE { return None } if self.is_word_in(x, edges) { return Some(p) } }
        None
    }

    // ---------- узнавание ----------

    /// Разобрать текст по опыту, ничего не записывая.
    pub fn read(&self, bytes: &[u8]) -> Vec<Unit> { self.cuts(bytes, 1).pop().unwrap() }

    /// Лучшие `top` разборов, лучший последним.
    fn cuts(&self, bytes: &[u8], top: usize) -> Vec<Vec<Unit>> {
        let sr = seek_signs::learn(bytes);
        type Signs = (Vec<(Vec<u8>, Option<Id>)>, Vec<Id>);
        let sign = |u: &[u8]| self.store.find(&u.iter().map(|&x| x as Id).collect::<Vec<_>>()).filter(|&i| self.store.on(i, SIGN));
        let split = |json: bool| -> Signs {
            // Вопрос без обёртки сравнивается с обёрнутым текстом: перенос
            // строки и кавычка ищутся под своей записью.
            let bare = json && !(0..bytes.len()).any(|i| kinds::escape_len(&bytes[i..]) > 0);
            let mut signs = vec![];
            seek_signs::cut(bytes, &sr, json && !bare, |u| {
                let inside = if bare { kinds::escaped(u).and_then(sign) } else { None };
                signs.push((u.to_vec(), inside.or_else(|| sign(u))));
            });
            let ids = signs.iter().map(|s| s.1.unwrap_or(NONE)).collect();
            (signs, ids)
        };
        let plain = split(false);
        let json = if self.rules.iter().any(|r| r.kind == kinds::JSON) { split(true) } else { (vec![], vec![]) };
        let of = |e: &(&[Id], u8)| if e.1 == kinds::JSON { &json } else { &plain };
        // Опыт бывает разный: книга, партии, код. Подходит то правило, при
        // котором запись текста уже знакомыми словами выходит короче.
        let mut seen: Vec<(&[Id], u8)> = self.rules.iter().map(|r| (&r.edges[..], r.kind)).collect();
        seen.sort();
        seen.dedup();
        if seen.is_empty() { seen.push((&[], kinds::SELF)) }
        // Длинному тексту для выбора хватает начала.
        let n = self.row.len() as f64 + 1.0;
        let cost = |e: (&[Id], u8)| { let (s, i) = of(&e); let h = i.len().min(4000); self.units(&s[..h], &i[..h], e) }.iter().map(|u| match u.id {
            Some(id) => (n / self.count[id as usize] as f64).log2(),
            None => n.log2() + 5.0 * u.bytes.len() as f64,
        }).sum::<f64>();
        let mut by: Vec<(f64, (&[Id], u8))> = seen.iter().map(|e| (cost(*e), *e)).collect();
        by.sort_by(|a, b| b.0.total_cmp(&a.0));
        by[by.len().saturating_sub(top)..].iter().map(|e| { let (s, i) = of(&e.1); self.units(s, i, e.1) }).collect()
    }

    fn units(&self, signs: &[(Vec<u8>, Option<Id>)], ids: &[Id], (edges, kind): (&[Id], u8)) -> Vec<Unit> {
        let mut out = vec![];
        let mut i = 0;
        while i < signs.len() {
            let mut j = i + 1;
            let edge = edges.contains(&ids[i]);
            if edge { while j < ids.len() && ids[j] == ids[i] { j += 1 } }
            else if !edges.is_empty() { while j < ids.len() && !edges.contains(&ids[j]) { j += 1 } }
            else {
                // Без границ: самый длинный известный кусок с этого места.
                for k in (i + 2..=(i + 40).min(ids.len())).rev() {
                    if ids[i..k].contains(&NONE) { continue }
                    if self.store.find(&ids[i..k]).is_some_and(|x| self.store.on(x, WORD)) { j = k; break }
                }
            }
            if kind == kinds::DENSE && !edge && !edges.is_empty() {
                // Знакомое слово берётся целиком, остальное режется по опыту.
                let mut a = i;
                for w in self.dense_model.split(&ids[i..j]) {
                    let b = a + w.len();
                    let id = if w.contains(&NONE) { None } else { self.store.find(&w).filter(|&x| self.in_row(x)) };
                    out.push(Unit { bytes: signs[a..b].iter().flat_map(|s| s.0.clone()).collect(), id, edge });
                    a = b;
                }
                i = j;
                continue;
            }
            let id = if ids[i..j].contains(&NONE) { None } else { self.store.find(&ids[i..j]).filter(|&x| self.in_row(x)) };
            out.push(Unit { bytes: signs[i..j].iter().flat_map(|s| s.0.clone()).collect(), id, edge });
            i = j;
        }
        out
    }

    /// Формы слова: оно само, двойник по первому знаку, родня по основе.
    pub fn forms(&self, u: &Unit) -> Vec<(Id, f64)> {
        let mut out: Vec<(Id, f64)> = vec![];
        let sr = seek_signs::learn(&u.bytes);
        let mut signs: Vec<Id> = vec![];
        seek_signs::cut(&u.bytes, &sr, false, |b| signs.push(self.store.find(&b.iter().map(|&x| x as Id).collect::<Vec<_>>()).unwrap_or(NONE)));
        if signs.contains(&NONE) || signs.is_empty() { return out }
        let mut variants = vec![(signs.clone(), 1.0)];
        let mut tw: Vec<Id> = self.twin.get(&signs[0]).cloned().unwrap_or_default();
        for t in tw.clone() { for &x in self.twin.get(&t).into_iter().flatten() { if x != signs[0] && !tw.contains(&x) { tw.push(x) } } }
        for t in tw { let mut v = signs.clone(); v[0] = t; variants.push((v, 0.95)) }
        for (v, k) in variants {
            if let Some(id) = self.store.find(&v).filter(|&i| self.in_row(i)) { out.push((id, k)) }
            let split: Option<Vec<Id>> = self.parts.split(&v).iter().map(|q| self.store.find(q)).collect();
            let Some(st) = split.and_then(|s| self.stem(&s)) else { continue };
            for &w in self.family.get(&st).into_iter().flatten() {
                if self.store.body(w)[0] == v[0] { out.push((w, 0.7 * k)) }
            }
        }
        let mut have = HashSet::new();
        out.retain(|x| have.insert(x.0));
        // Основа незнакома: слова с тем же началом, у которых отличается только конец.
        if out.is_empty() && signs.len() >= 4 {
            let mut heads = vec![signs[0]];
            for i in 0..2 { for h in heads.clone() { heads.extend(self.twin.get(&h).into_iter().flatten()) } if i == 1 { heads.sort(); heads.dedup() } }
            for id in self.types() {
                let b = self.store.body(id);
                if b.len() < 3 || self.store.on(id, SIGN) || !heads.contains(&b[0]) { continue }
                let same = 1 + b[1..].iter().zip(&signs[1..]).take_while(|(x, y)| x == y).count();
                if same >= 3 && same * 4 >= 3 * b.len().max(signs.len()) { out.push((id, 0.5)) }
            }
        }
        if out.is_empty() && signs.len() >= 2 {
            for id in self.types() {
                if !self.store.on(id, SIGN) && self.store.body(id).windows(signs.len()).any(|w| w == signs) { out.push((id, 0.5)) }
            }
            out.sort_by_key(|x| std::cmp::Reverse(self.count[x.0 as usize]));
            out.truncate(200);
        }
        out
    }

    /// Родня слова: слова с той же основой.
    pub fn kin(&self, id: Id) -> Vec<Id> {
        let mut v: Vec<Id> = self.split.get(&id).and_then(|s| self.stem(s)).and_then(|s| self.family.get(&s)).into_iter().flatten().copied().filter(|&w| w != id).collect();
        v.sort_by_key(|&w| (std::cmp::Reverse(self.count[w as usize]), w));
        v
    }

    pub fn quote(&self, p: u32) -> (u32, u32) {
        let json = self.pieces.get(self.piece_at(p)).is_some_and(|b| self.rules[b.rule as usize].kind == kinds::JSON);
        let ends = |x: Id| x != NONE && self.store.on(x, GAP) && { let b = self.store.bytes(x); b.contains(&b'\n') || (json && b.starts_with(b"\\n")) };
        // Настоящий перенос внутри JSON отделяет одну запись от другой.
        let record = |x: Id| json && self.store.bytes(x)[0] != b'\\';
        let (mut a, mut b) = (p as usize, p as usize + 1);
        let size = |x: Id| self.store.size(x) as i32;
        // Строка кода без соседних мало что говорит: берётся по две рядом.
        let more = if json { 2 } else { 0 };
        let (mut left, mut lines) = (260, more);
        while a > 0 && left > 0 && self.row[a - 1] != NONE {
            if ends(self.row[a - 1]) { if lines == 0 || record(self.row[a - 1]) { break } lines -= 1 }
            a -= 1;
            left -= size(self.row[a]);
        }
        (left, lines) = (left + 260, more);
        while b < self.row.len() && left > 0 && self.row[b] != NONE {
            if ends(self.row[b]) { if lines == 0 || record(self.row[b]) { break } lines -= 1 }
            left -= size(self.row[b]);
            b += 1;
        }
        (a as u32, b as u32)
    }

    /// Рядом: слова, которые стоят возле данных чаще, чем вышло бы случайно.
    pub fn near(&self, ids: &[(Id, f64)], top: usize) -> Vec<(Id, f64, u32)> {
        let own: HashSet<Id> = ids.iter().map(|x| x.0).collect();
        let mut c: HashMap<Id, u32> = HashMap::new();
        let (mut slots, mut places) = (0u32, 0);
        let mut where_: HashSet<usize> = HashSet::new();
        for &(id, _) in ids {
            for p in self.at_any(id, 4000) {
                places += 1;
                where_.insert(self.piece_at(p));
                let mut had = HashSet::new();
                for dir in [-1i64, 1] {
                    for k in 1..=16 {
                        let q = p as i64 + dir * k;
                        if q < 0 || q as usize >= self.row.len() || self.row[q as usize] == NONE { break }
                        let x = self.row[q as usize];
                        if !self.is_word(x) || own.contains(&x) { continue }
                        slots += 1;
                        if had.insert(x) { *c.entry(x).or_default() += 1 }
                    }
                }
            }
            if places > 12000 { break }
        }
        // Случайность считается по тем кускам, где вопрос вообще встречается:
        // иначе в русской книге редкостью покажется союз «и».
        let part: f64 = where_.iter().map(|&i| (self.pieces[i].end - self.pieces[i].start) as f64).sum::<f64>() / self.row.len().max(1) as f64;
        let n = (self.words as f64 * part).max(1.0);
        let mut v: Vec<(Id, f64, u32)> = c.into_iter().filter(|x| x.1 >= 2 || self.words < 3000).map(|(x, k)| {
            let want = self.count[x as usize] as f64 / n * slots as f64;
            (x, k as f64 * (k as f64 / want.max(0.05)).log2(), k)
        }).filter(|x| x.1 > 1.3 * x.2 as f64).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        // Одна основа, один ответ.
        let mut stems = HashSet::new();
        v.retain(|x| { let k = self.split.get(&x.0).and_then(|s| self.stem(s)).unwrap_or(x.0); stems.insert(k) });
        v.truncate(top);
        v
    }

    /// На том же месте: слова, которые бывают между теми же соседями.
    pub fn instead(&self, id: Id, top: usize) -> Vec<(Id, u32)> {
        let mut ctx: HashSet<(Id, Id)> = HashSet::new();
        for p in self.at(id).take(3000) {
            if let (Some(a), Some(b)) = (self.prev_word(p as usize), self.next_word(p as usize)) { ctx.insert((a, b)); }
        }
        if ctx.len() < 2 { return vec![] }
        // Искать от более редкого из двух соседей: просматриваются только его
        // места, а не вся память.
        let mut from: HashMap<(Id, bool), HashSet<Id>> = HashMap::new();
        for &(a, b) in &ctx {
            let left = self.count[a as usize] <= self.count[b as usize];
            from.entry(if left { (a, true) } else { (b, false) }).or_default().insert(if left { b } else { a });
        }
        let mut from: Vec<_> = from.into_iter().collect();
        from.sort_by_key(|x| (self.count[x.0 .0 as usize], x.0));
        let mut left = 400_000usize;
        let mut hit: HashMap<Id, HashSet<(Id, Id)>> = HashMap::new();
        for ((n, right), others) in from {
            for p in self.at(n).take(20_000) {
                if left == 0 { break }
                left -= 1;
                let step = |p: usize| if right { self.next_at(p) } else { self.prev_at(p) };
                let Some(m) = step(p as usize) else { continue };
                let Some(o) = step(m) else { continue };
                let (w, o) = (self.row[m], self.row[o]);
                if w != id && others.contains(&o) { hit.entry(w).or_default().insert(if right { (n, o) } else { (o, n) }); }
            }
        }
        let mut v: Vec<(Id, u32)> = hit.into_iter().map(|(x, s)| (x, s.len() as u32)).filter(|x| x.1 >= 2).collect();
        let score = |x: &(Id, u32)| x.1 as f64 / (self.count[x.0 as usize] as f64 + 10.0).sqrt();
        v.sort_by(|a, b| score(b).total_cmp(&score(a)).then(a.0.cmp(&b.0)));
        v.truncate(top);
        v
    }

    /// Ответ на вопрос: формы слов вопроса, места, где они сходятся, и соседи.
    pub fn ask(&self, q: &str, top: usize) -> (Vec<(String, Vec<(Id, f64)>)>, Vec<Place>, Vec<(Id, f64, u32)>) {
        // Если фраза дословно стоит в памяти, верен тот разбор, при котором
        // она находится; иначе самый короткий.
        let mut cuts = self.cuts(q.as_bytes(), usize::MAX);
        let exact = |u: &[Unit]| -> Vec<u32> {
            if u.iter().filter(|u| !u.edge).count() < 2 { return vec![] }
            u.iter().map(|u| u.id).collect::<Option<Vec<Id>>>().map_or(vec![], |b| self.at_row(&b, 600))
        };
        let found: Vec<Vec<u32>> = cuts.iter().map(|u| exact(u)).collect();
        let pick = (0..cuts.len()).max_by_key(|&i| (found[i].len(), i)).unwrap();
        let units = cuts.swap_remove(pick);
        let exact = &found[pick];
        let terms: Vec<(String, Vec<(Id, f64)>)> = units.iter().filter(|u| !u.edge)
            .map(|u| (crate::show(&u.bytes), self.forms(u))).collect();
        let n = self.words.max(1) as f64;
        let mut hits: Vec<(u32, usize, f64)> = vec![];
        let mut weights: Vec<(f64, usize)> = vec![];
        for (t, (_, forms)) in terms.iter().enumerate() {
            let total: u32 = forms.iter().map(|f| self.count[f.0 as usize]).sum();
            if total == 0 { continue }
            let w = (n / total as f64).log2().max(0.1);
            for &(id, k) in forms { hits.extend(self.at(id).take(20000).map(|p| (p, t, k * w))) }
            weights.push((w, t));
        }
        // Соседи ищутся у самых весомых слов вопроса, а не у предлогов.
        let top_w = weights.iter().fold(0f64, |a, x| a.max(x.0));
        let all: Vec<(Id, f64)> = weights.iter().filter(|x| x.0 > top_w - 2.5).flat_map(|x| terms[x.1].1.iter().copied()).take(60).collect();
        let near = self.near(&all, 12);
        let helper: HashMap<Id, f64> = near.iter().enumerate().map(|(i, x)| (x.0, 0.6 / (1.0 + i as f64 * 0.3))).collect();
        hits.sort_by_key(|h| h.0);
        let (mut cand, mut lo) = (Vec::<(f64, u32)>::new(), 0);
        for i in 0..hits.len() {
            while hits[i].0 - hits[lo].0 > 40 { lo += 1 }
            let mut best = vec![0f64; terms.len()];
            for h in &hits[lo..=i] { best[h.1] = best[h.1].max(h.2) }
            let span = (hits[i].0 - hits[lo].0) as f64;
            cand.push((best.iter().sum::<f64>() * (1.0 - span / 400.0), hits[i].0));
        }
        // Точная фраза стоит впереди любых совпадений вразброс.
        cand.extend(exact.iter().map(|&p| (1000.0, p)));
        cand.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        cand.truncate(600);
        let mut pl: Vec<Place> = cand.iter().map(|&(s, p)| {
            let (from, to) = self.quote(p);
            let mut had = HashSet::new();
            let extra: f64 = self.row[from as usize..to as usize].iter().filter(|x| had.insert(**x)).filter_map(|x| helper.get(x)).sum();
            let short = if to - from < 8 { 0.6 } else { 1.0 };
            Place { piece: self.piece_at(p), at: p, from, to, score: (s + extra) * short }
        }).collect();
        pl.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.at.cmp(&b.at)));
        let mut taken: Vec<(u32, u32)> = vec![];
        let mut said = HashSet::new();
        pl.retain(|p| {
            let ok = taken.len() < top && taken.iter().all(|t| p.to <= t.0 || p.from >= t.1) && said.insert(self.text(p.from, p.to));
            if ok { taken.push((p.from, p.to)) }
            ok
        });
        (terms, pl, near)
    }

    // ---------- сборка ----------

    fn rule_of(&self, id: Id) -> Option<usize> { self.at(id).next().map(|p| self.pieces[self.piece_at(p)].rule as usize) }
    fn unsign(&self, w: &[Id]) -> Vec<u8> { let mut v = vec![]; w.iter().for_each(|&s| self.store.write_bytes(s, &mut v)); v }

    /// Собрать слова, которых не было, из половин известных слов того же
    /// правила границ. `of`: ряд знаков, вокруг которого собирать; без него
    /// собирается всё. Собранное в память не пишется.
    pub fn variants(&self, rule: usize, of: Option<&[Id]>, top: usize) -> Vec<Variant> {
        if self.rules[rule].edges.is_empty() || self.rules[rule].kind == kinds::DENSE { return vec![] }
        let words: Vec<&[Id]> = self.class(0, 0, rule, if of.is_some() { CLASS_ASKED } else { CLASS }).0.into_iter().map(|w| self.store.body(w)).collect();
        let have: HashSet<&[Id]> = words.iter().copied().collect();
        let Table { num, half, pairs } = Table::new(words.iter().copied());
        let only: Option<HashSet<u32>> = of.map(|w| (assemble::HEAD..=w.len()).filter(|k| w.len() - k <= assemble::TAIL).filter_map(|k| num.get(&w[..k]).copied()).collect());
        let mut made: HashMap<Vec<Id>, (f32, f32, u32, u32, u32)> = HashMap::new();
        for h in holes(&pairs, &assemble::WORDS, only.as_ref()) {
            let w = [half[h.head as usize], half[h.tail as usize]].concat();
            if have.contains(&w[..]) || self.store.find(&w).is_some_and(|i| self.in_row(i)) { continue }
            made.entry(w).and_modify(|x| x.1 += 1.0).or_insert((h.score, 1.0, h.head, h.tail, h.because));
        }
        let mut v: Vec<(f32, Vec<Id>, u32, u32, u32)> = made.into_iter().map(|(w, x)| (x.0 + assemble::AGREE * x.1.ln(), w, x.2, x.3, x.4)).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        v.truncate(top);
        v.into_iter().map(|(score, w, h, t, l)| Variant { bytes: self.unsign(&w), head: self.unsign(half[h as usize]), tail: self.unsign(half[t as usize]), like: self.unsign(half[l as usize]), score }).collect()
    }
    /// Варианты вокруг известного слова.
    pub fn variants_of(&self, id: Id, top: usize) -> Vec<Variant> {
        let Some(r) = self.rule_of(id) else { return vec![] };
        if !self.store.on(id, WORD) || self.store.on(id, SIGN) { return vec![] }
        self.variants(r, Some(self.store.body(id)), top).into_iter().filter(|v| v.score >= assemble::WEAK).collect()
    }
    /// Собрала бы память это слово сама? Спрашивают о слове, которого не было.
    /// Ниже `assemble::WEAK` сборка возможна, но ответом «складывается» не служит.
    pub fn would_make(&self, word: &[u8]) -> Option<Variant> { self.would_make_all(&[word]).pop().unwrap() }
    /// То же для многих слов сразу: таблица строится один раз на всех.
    pub fn would_make_all(&self, words: &[&[u8]]) -> Vec<Option<Variant>> {
        let cut: Vec<Vec<Id>> = words.iter().map(|word| {
            let mut w: Vec<Id> = vec![];
            seek_signs::cut(word, &seek_signs::learn(word), false, |b| w.push(self.store.find(&b.iter().map(|&x| x as Id).collect::<Vec<_>>()).unwrap_or(NONE)));
            w
        }).collect();
        let mut out: Vec<Option<Variant>> = words.iter().map(|_| None).collect();
        let mut tried: Vec<usize> = vec![];
        for (i, r) in self.rules.iter().enumerate().rev() {
            // У правил с одними знаками и одним разделителем класс слов общий.
            let same = |q: &Rule| q.signs == r.signs && q.edges.first() == r.edges.first() && kinds::akin(q.kind, kinds::SELF);
            if !kinds::akin(r.kind, kinds::SELF) || r.edges.is_empty() || tried.iter().any(|&t| same(&self.rules[t])) { continue }
            tried.push(i);
            let mine: Vec<&Rule> = self.rules.iter().filter(|q| same(q)).collect();
            let ask: Vec<usize> = (0..cut.len()).filter(|&k| cut[k].len() >= assemble::HEAD && !cut[k].contains(&NONE)
                && mine.iter().any(|q| cut[k].iter().all(|s| q.seen.binary_search(s).is_ok()))).collect();
            if ask.is_empty() { continue }
            let table = Table::new(self.class(0, 0, i, CLASS_ASKED).0.into_iter().map(|w| self.store.body(w)));
            let mut want: HashMap<(u32, u32), usize> = HashMap::new();
            for &k in &ask {
                let w = &cut[k];
                for h in assemble::HEAD..=w.len() {
                    if w.len() - h > assemble::TAIL { continue }
                    if let (Some(&x), Some(&y)) = (table.num.get(&w[..h]), table.num.get(&w[h..])) { want.insert((x, y), k); }
                }
            }
            let only: HashSet<u32> = want.keys().map(|x| x.0).collect();
            let mut made: HashMap<usize, (f32, f32, u32, u32, u32)> = HashMap::new();
            for h in assemble::holes_at(&table.pairs, &assemble::WORDS, Some(&only), Some(&want)) {
                let k = want[&(h.head, h.tail)];
                if self.store.find(&cut[k]).is_some_and(|i| self.in_row(i)) { continue }
                made.entry(k).and_modify(|x| x.1 += 1.0).or_insert((h.score, 1.0, h.head, h.tail, h.because));
            }
            for (k, x) in made {
                let score = x.0 + assemble::AGREE * x.1.ln();
                if out[k].as_ref().is_some_and(|v| v.score >= score) { continue }
                let half = |i: u32| self.unsign(table.half[i as usize]);
                out[k] = Some(Variant { bytes: words[k].to_vec(), head: half(x.2), tail: half(x.3), like: half(x.4), score });
            }
        }
        out
    }
    /// Что могло бы стоять сразу после слова, хотя ни разу не стояло.
    pub fn could_follow(&self, id: Id, top: usize) -> Vec<(Id, Id)> {
        let Some(rule) = self.rule_of(id) else { return vec![] };
        let gap = self.rules[rule].edges.first().copied();
        let mut pairs = vec![];
        for p in self.pieces.iter().rev().filter(|p| self.rules[p.rule as usize].edges.first().copied() == gap && kinds::akin(self.rules[p.rule as usize].kind, self.rules[rule].kind)) {
            if pairs.len() > WINDOW { break }
            for q in p.start as usize..p.end as usize {
                let (Some(&g), Some(&b)) = (self.row.get(q + 1), self.row.get(q + 2)) else { continue };
                let edges = &self.rules[p.rule as usize].edges;
                if Some(g) == gap && self.is_word_in(self.row[q], edges) && self.is_word_in(b, edges) { pairs.push((self.row[q], b)) }
            }
        }
        holes(&pairs, &assemble::LINKS, Some(&HashSet::from([id]))).into_iter().take(top).map(|h| (h.tail, h.because)).collect()
    }

    /// Мера нового: сколько битов стоит каждое слово, если знать прошлое.
    pub fn surprise(&self, units: &[Unit]) -> Vec<f64> {
        let n = self.words as f64 + 1.0;
        let kinds = self.split.len() as f64 + 1.0;
        let mut prev: Option<Id> = None;
        units.iter().map(|u| {
            if u.edge { return 0.0 }
            let pw = match u.id {
                Some(id) => self.count[id as usize] as f64 / (n + kinds),
                None => {
                    let signs = String::from_utf8_lossy(&u.bytes).chars().count() as f64;
                    kinds / (n + kinds) * 2f64.powf(-3.0 * signs.min(12.0))
                }
            };
            let mut p = pw;
            if let (Some(a), Some(b)) = (prev, u.id) {
                let (ca, cb) = (self.count[a as usize], self.count[b as usize]);
                let cap = 3000;
                let (k, seen) = if ca <= cb {
                    (self.at(a).take(cap).filter(|&p| self.next_word(p as usize) == Some(b)).count(), ca.min(cap as u32))
                } else {
                    let k = self.at(b).take(cap).filter(|&p| self.prev_word(p as usize) == Some(a)).count();
                    (k * cb.max(1) as usize / cb.min(cap as u32).max(1) as usize, ca)
                };
                p = (k as f64 + 4.0 * pw) / (seen as f64 + 4.0);
            }
            prev = u.id;
            -p.log2()
        }).collect()
    }

    pub fn ram(&self) -> usize {
        self.store.ram() + self.row.len() * 9 + self.count.len() * 8 + self.split.len() * 60
    }

    /// Пересчитать всё выводимое после загрузки.
    pub(crate) fn derive(&mut self) {
        let row = std::mem::take(&mut self.row);
        let busy = std::mem::take(&mut self.busy);
        let count = std::mem::take(&mut self.count);
        self.back.clear();
        self.last.clear();
        for id in row { self.push(id) }
        self.busy = busy;
        for id in 0..self.store.len() as Id { if self.store.on(id, PHRASE) && id >= 256 { self.note_head(id); } }
        self.count = count;
        self.words = self.row.iter().filter(|&&x| self.is_word(x)).count() as u32;
        let types = self.types();
        for p in &self.pieces {
            if self.rules[p.rule as usize].kind != kinds::DENSE { continue }
            for &w in &self.row[p.start as usize..p.end as usize] {
                if self.store.on(w, GAP) && !self.store.on(w, WORD) { continue }
                let k = if self.store.on(w, SIGN) { vec![w] } else { self.store.body(w).to_vec() };
                *self.dense.entry(k).or_default() += 1;
            }
        }
        self.dense_model = Parts::of(&self.dense, true, DENSE_LONG);
        let splits: Vec<Vec<Id>> = self.split.values().cloned().collect();
        for s in &splits { self.count_split(s, true) }
        self.parts = Parts::of(&self.stock, false, LONG);
        self.split_words(&[]);
        self.find_twins(&types);
    }
}
