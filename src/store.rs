//! Хранилище вещей. Паспорт:
//! кто: единственное место, где лежат тела вещей;
//! принимает: состав (список уже известных вещей) и полку;
//! отдаёт: номер вещи; одинаковое содержимое всегда даёт один и тот же номер;
//! зовёт: array;
//! меняет: себя: добавляет вещь или полку;
//! не делает: не знает, что такое слово и текст; тело после рождения не меняет;
//! при замене: номера зависят от порядка чтения; то, что живёт вне памяти, должно держаться за содержимое, а не за номер.
//!
//! Адрес вещи считается от её байтов, а не от способа сборки. Хэш составной:
//! H(ab) = H(a) * B^|b| + H(b), поэтому он выводится из адресов частей без
//! раскрытия вещи до байтов. Тело после рождения не меняется.

use crate::array::Array;

pub type Id = u32;
pub const NONE: u32 = u32::MAX;

/// Полка это роль вещи, а не её копия: одна вещь может стоять на нескольких.
pub const SIGN: u8 = 1;
pub const PART: u8 = 2;
pub const WORD: u8 = 4;
pub const PHRASE: u8 = 8;
pub const GAP: u8 = 16;
/// Вещь родилась по подсказке типа данных, а не найдена вслепую.
pub const HINT: u8 = 32;

const P: u64 = (1 << 61) - 1;
const B: u64 = 0x1a2b_3c4d_5e6f_7081 % P;

fn mul(a: u64, b: u64) -> u64 {
    let r = a as u128 * b as u128;
    let s = (r & P as u128) as u64 + (r >> 61) as u64;
    if s >= P { s - P } else { s }
}
fn pow(mut e: u32) -> u64 {
    let (mut r, mut b) = (1, B);
    while e > 0 {
        if e & 1 == 1 { r = mul(r, b) }
        b = mul(b, b);
        e >>= 1;
    }
    r
}
fn join(a: u64, b: u64, blen: u32) -> u64 {
    let s = mul(a, pow(blen)) + b;
    if s >= P { s - P } else { s }
}

/// Параллельные массивы: одна вещь, одна строка во всех массивах.
#[derive(Clone, Default)]
pub struct Store {
    pub body_end: Array<u32>,
    pub body: Array<Id>,
    pub shelf: Array<u8>,
    pub(crate) size: Array<u32>,
    pub(crate) hash: Array<u64>,
    pub(crate) table: Array<u32>,
    pub(crate) up_head: Array<u32>,
    pub(crate) up_next: Array<u32>,
    pub(crate) up_parent: Array<Id>,
}

impl Store {
    /// Дно: 256 байтов.
    pub fn new() -> Self {
        let mut s = Store { table: vec![NONE; 1 << 12].into(), ..Default::default() };
        for b in 0..256u32 {
            s.push_row(&[], (b as u64 + 1) % P, 1, 0);
        }
        s
    }
    pub fn len(&self) -> usize { self.size.len() }
    pub fn is_empty(&self) -> bool { false }
    pub fn size(&self, id: Id) -> u32 { self.size[id as usize] }
    pub fn body(&self, id: Id) -> &[Id] {
        let i = id as usize;
        let a = if i == 0 { 0 } else { self.body_end[i - 1] as usize };
        &self.body[a..self.body_end[i] as usize]
    }
    pub fn on(&self, id: Id, shelf: u8) -> bool { self.shelf[id as usize] & shelf != 0 }

    fn address(&self, body: &[Id]) -> (u64, u32) {
        let (mut h, mut n) = (0, 0);
        for &c in body {
            h = join(h, self.hash[c as usize], self.size[c as usize]);
            n += self.size[c as usize];
        }
        (h, n)
    }
    fn slot(&self, h: u64, n: u32, body: &[Id]) -> (usize, Option<Id>) {
        let m = self.table.len() - 1;
        let mut i = (h ^ (h >> 29)) as usize & m;
        loop {
            let id = self.table[i];
            if id == NONE { return (i, None) }
            if self.hash[id as usize] == h && self.size[id as usize] == n {
                let mut want = Vec::with_capacity(n as usize);
                body.iter().for_each(|&c| self.write_bytes(c, &mut want));
                if self.bytes(id) == want { return (i, Some(id)) }
            }
            i = (i + 1) & m;
        }
    }
    /// Найти вещь по содержимому, ничего не создавая.
    pub fn find(&self, body: &[Id]) -> Option<Id> {
        if body.len() == 1 { return Some(body[0]) }
        let (h, n) = self.address(body);
        self.slot(h, n, body).1
    }
    /// Поставить вещь на полку; при необходимости родить её.
    pub fn intern(&mut self, body: &[Id], shelf: u8) -> (Id, bool) {
        debug_assert!(!body.is_empty());
        if body.len() == 1 {
            self.shelf[body[0] as usize] |= shelf;
            return (body[0], false);
        }
        let (h, n) = self.address(body);
        if let (_, Some(id)) = self.slot(h, n, body) {
            self.shelf[id as usize] |= shelf;
            return (id, false);
        }
        (self.push_row(body, h, n, shelf), true)
    }
    fn push_row(&mut self, body: &[Id], h: u64, n: u32, shelf: u8) -> Id {
        if (self.len() + 1) * 2 > self.table.len() { self.grow() }
        let id = self.len() as Id;
        self.body.extend(body);
        self.body_end.push(self.body.len() as u32);
        self.shelf.push(shelf);
        self.size.push(n);
        self.hash.push(h);
        self.up_head.push(NONE);
        let m = self.table.len() - 1;
        let mut i = (h ^ (h >> 29)) as usize & m;
        while self.table[i] != NONE { i = (i + 1) & m }
        self.table[i] = id;
        // Обратная связь: каждая часть узнаёт, куда вошла.
        for (k, &c) in body.iter().enumerate() {
            if body[..k].contains(&c) { continue }
            self.up_parent.push(id);
            let next = self.up_head[c as usize];
            self.up_next.push(next);
            self.up_head[c as usize] = self.up_parent.len() as u32 - 1;
        }
        id
    }
    fn grow(&mut self) {
        let m = self.table.len() * 2 - 1;
        let mut t = vec![NONE; m + 1];
        for id in 0..self.len() {
            let h = self.hash[id];
            let mut i = (h ^ (h >> 29)) as usize & m;
            while t[i] != NONE { i = (i + 1) & m }
            t[i] = id as u32;
        }
        self.table = t.into();
    }
    /// Куда входит вещь (от новых к старым).
    pub fn up(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        let mut e = self.up_head[id as usize];
        std::iter::from_fn(move || {
            if e == NONE { return None }
            let p = self.up_parent[e as usize];
            e = self.up_next[e as usize];
            Some(p)
        })
    }
    pub fn write_bytes(&self, id: Id, out: &mut Vec<u8>) {
        if id < 256 { out.push(id as u8); return }
        for &c in self.body(id) { self.write_bytes(c, out) }
    }
    pub fn bytes(&self, id: Id) -> Vec<u8> {
        let mut v = Vec::with_capacity(self.size(id) as usize);
        self.write_bytes(id, &mut v);
        v
    }
    pub fn text(&self, id: Id) -> String { crate::show(&self.bytes(id)) }

    /// Восстановить из сохранённых тел: адреса, размеры и связи вверх
    /// пересчитываются, поэтому испорченное тело не пройдёт незамеченным.
    pub fn rebuild(body_end: &[u32], body: &[Id], shelf: &[u8]) -> Option<Self> {
        let mut s = Store::new();
        if body_end.len() < 256 || shelf.len() != body_end.len() { return None }
        s.shelf[..256].copy_from_slice(&shelf[..256]);
        for id in 256..body_end.len() {
            let (a, b) = (body_end[id - 1] as usize, body_end[id] as usize);
            let bd = body.get(a..b)?;
            if bd.len() < 2 || bd.iter().any(|&c| c as usize >= id) { return None }
            if s.intern(bd, shelf[id]) != (id as Id, true) { return None }
        }
        Some(s)
    }
    /// Сколько байтов занято в памяти и не лежит в снимке.
    pub fn ram(&self) -> usize {
        self.body_end.held() + self.body.held() + self.shelf.held() + self.size.held() + self.hash.held() + self.table.held()
            + self.up_head.held() + self.up_next.held() + self.up_parent.held()
    }
}
