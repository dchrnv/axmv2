//! Снимок и журнал. Паспорт:
//! кто: хранит память на диске и переживает обрыв записи;
//! принимает: память или новый кусок;
//! отдаёт: память после перезапуска;
//! зовёт: array, memory, store, times;
//! меняет: файлы `snapshot.ax` и `journal.ax`;
//! не делает: не решает, что хранить: пишет всё, что принято;
//! при замене: новое кладётся новым разделом; старые файлы обязаны открываться.
//!
//! Снимок второго вида: заголовок и массивы памяти как они есть, каждый с
//! начала своей ступени. Память открывает их на месте и читает с диска только
//! то, к чему обращается. Первый вид (`save`, `load`) сжатый, один сплошной ряд
//! байтов: им пользуется страница, и такие файлы по-прежнему открываются.
//! У каждого раздела контрольная сумма. Журнал: записи «длина, сумма, имя,
//! байты»; оборванный хвост отбрасывается.

use crate::array::Bits;
use crate::memory::*;
use crate::store::*;

const MAGIC: &[u8; 8] = b"AXPROTO\0";
const VERSION: u32 = 1;

#[derive(Default)]
struct W(Vec<u8>);
impl W {
    fn u(&mut self, x: u32) { self.0.extend(x.to_le_bytes()) }
    fn v(&mut self, x: &[u32]) { self.u(x.len() as u32); x.iter().for_each(|&i| self.u(i)) }
    fn b(&mut self, x: &[u8]) { self.u(x.len() as u32); self.0.extend(x) }
}
struct R<'a>(&'a [u8]);
type Res<T> = Result<T, Error>;
const SHORT: Error = Error::Damaged("раздел оборван");
impl<'a> R<'a> {
    fn b(&mut self, n: usize) -> Res<&'a [u8]> { if n > self.0.len() { return Err(SHORT) } let (a, b) = self.0.split_at(n); self.0 = b; Ok(a) }
    fn u(&mut self) -> Res<u32> { Ok(u32::from_le_bytes(self.b(4)?.try_into().unwrap())) }
    fn v(&mut self) -> Res<Vec<u32>> { let n = self.u()? as usize; Ok(self.b(n.checked_mul(4).ok_or(SHORT)?)?.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()) }
    fn bs(&mut self) -> Res<&'a [u8]> { let n = self.u()? as usize; self.b(n) }
}

impl Memory {
    pub fn save(&self) -> Vec<u8> {
        let mut secs: Vec<([u8; 4], Vec<u8>)> = vec![];
        let mut w = W::default();
        w.v(&self.store.body_end); w.v(&self.store.body); w.b(&self.store.shelf);
        secs.push((*b"THNG", w.0));
        let mut w = W::default();
        w.v(&self.row); w.b(&(0..self.busy.len).map(|i| self.busy.get(i) as u8).collect::<Vec<_>>()); w.v(&self.count);
        secs.push((*b"ROW ", w.0));
        let mut w = W::default();
        w.u(self.pieces.len() as u32);
        for p in &self.pieces {
            w.b(p.name.as_bytes());
            for x in [p.start, p.end, p.bytes, p.rule, p.seen, p.born, p.hash as u32, (p.hash >> 32) as u32] { w.u(x) }
        }
        w.u(self.rules.len() as u32);
        for r in &self.rules { w.b(&r.signs); w.v(&r.edges); w.v(&r.seen) }
        secs.push((*b"PIEC", w.0));
        let mut w = W::default();
        w.u(self.splits().count() as u32);
        for (k, v) in self.splits() { w.u(k); w.v(v) }
        secs.push((*b"SPLT", w.0));
        let mut w = W::default();
        w.v(&self.rules.iter().flat_map(|r| [r.kind as u32, r.debt]).collect::<Vec<_>>());
        secs.push((*b"KIND", w.0));
        let mut out = W(MAGIC.to_vec());
        out.u(VERSION);
        out.u(secs.len() as u32);
        let mut off = 16 + secs.len() * 20;
        for (n, d) in &secs {
            out.0.extend(n); out.u(off as u32); out.u(d.len() as u32);
            out.0.extend(fnv(d).to_le_bytes());
            off += d.len();
        }
        for (_, d) in &secs { out.0.extend(d) }
        out.0
    }

    pub fn load(file: &[u8]) -> Res<Memory> {
        let mut r = R(file);
        if r.b(8)? != MAGIC { return Err(Error::Damaged("это не файл памяти")) }
        if r.u()? > VERSION { return Err(Error::Damaged("файл из более новой версии")) }
        let n = r.u()?;
        let (mut m, mut have) = (Memory::new(), 0);
        let mut splits: Vec<(Id, Vec<Id>)> = vec![];
        for _ in 0..n {
            let name = r.b(4)?;
            let (off, len) = (r.u()? as usize, r.u()? as usize);
            let sum = u64::from_le_bytes(r.b(8)?.try_into().unwrap());
            let d = off.checked_add(len).and_then(|e| file.get(off..e)).ok_or(SHORT)?;
            if fnv(d) != sum { return Err(Error::Damaged("контрольная сумма не сошлась")) }
            let mut d = R(d);
            match name {
                b"THNG" => { let (e, b) = (d.v()?, d.v()?); m.store = Store::rebuild(&e, &b, d.bs()?).ok_or(Error::Damaged("тела вещей"))?; have |= 1 }
                b"ROW " => { m.row = d.v()?.into(); m.busy = Bits::default(); d.bs()?.iter().for_each(|&b| m.busy.push(b != 0)); m.count = d.v()?.into(); have |= 2 }
                b"PIEC" => {
                    for _ in 0..d.u()? {
                        let name = String::from_utf8_lossy(d.bs()?).into_owned();
                        let mut x = [0; 8];
                        for y in &mut x { *y = d.u()? }
                        m.pieces.push(Piece { name, start: x[0], end: x[1], bytes: x[2], rule: x[3], seen: x[4], born: x[5], hash: x[6] as u64 | (x[7] as u64) << 32 });
                    }
                    for _ in 0..d.u()? { m.rules.push(Rule { signs: d.bs()?.try_into().map_err(|_| SHORT)?, edges: d.v()?, seen: d.v()?, ..Default::default() }) }
                    have |= 4
                }
                b"SPLT" => { for _ in 0..d.u()? { let k = d.u()?; splits.push((k, d.v()?)); } have |= 8 }
                // Раздела нет в файлах первого формата: там все правила слепые.
                b"KIND" => for (r, x) in m.rules.iter_mut().zip(d.v()?.chunks(2)) { r.kind = x[0] as u8; r.debt = x.get(1).copied().unwrap_or(0) },
                _ => {}
            }
        }
        let things = m.store.len() as u32;
        let ok = have == 15 && m.count.len() == things as usize && m.busy.len == m.row.len()
            && m.row.iter().all(|&x| x == NONE || x < things)
            && splits.iter().all(|(k, v)| *k < things && !v.is_empty() && v.iter().all(|&p| p < things))
            && m.pieces.iter().all(|p| p.start <= p.end && (p.end as usize) < m.row.len() && (p.rule as usize) < m.rules.len());
        if !ok { return Err(Error::Damaged("разделы не согласованы")) }
        for (k, v) in &splits { m.put_split(*k, v) }
        m.derive();
        Ok(m)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use crate::times::{Times, What};
    use crate::array::{bytes_of, Array, Plain, STEP};
    use std::{collections::HashMap, fs, io::Write, path::{Path, PathBuf}, sync::{Arc, Mutex, RwLock}};

    impl From<std::io::Error> for Error { fn from(e: std::io::Error) -> Self { Error::Io(e.to_string()) } }

    /// Столько памяти держится при себе, прежде чем отложить её на диск.
    const HEAVY: usize = 128 << 20;
    /// Номер второго вида снимка.
    const LAID: u32 = 2;
    /// Имя, длина значения, место, число значений, сумма.
    const LINE: usize = 32;

    /// Сумма раздела: восемь байтов за шаг. Любое одно изменённое слово её меняет.
    struct Sum { h: [u64; 4], rest: Vec<u8> }
    impl Sum {
        fn new() -> Self { Sum { h: [1, 2, 3, 4], rest: vec![] } }
        fn turn(h: &mut [u64; 4], b: &[u8]) {
            for c in b.chunks_exact(32) {
                for (h, w) in h.iter_mut().zip(c.chunks_exact(8)) { *h = (*h ^ u64::from_le_bytes(w.try_into().unwrap())).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29) }
            }
        }
        fn feed(&mut self, mut b: &[u8]) {
            if !self.rest.is_empty() {
                let k = (32 - self.rest.len()).min(b.len());
                self.rest.extend_from_slice(&b[..k]);
                b = &b[k..];
                if self.rest.len() < 32 { return }
                Self::turn(&mut self.h, &self.rest);
                self.rest.clear();
            }
            let k = b.len() / 32 * 32;
            Self::turn(&mut self.h, &b[..k]);
            self.rest.extend_from_slice(&b[k..]);
        }
        fn done(mut self) -> u64 {
            self.rest.push(1);
            self.rest.resize(32, 0);
            Self::turn(&mut self.h, &self.rest);
            self.h.iter().fold(0, |a, &x| (a ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(31))
        }
    }
    /// Пишет разделы один за другим, не собирая файл в памяти.
    struct Out { f: std::io::BufWriter<fs::File>, at: u64, sum: Sum, from: u64, lines: Vec<u8>, n: u32 }
    impl Out {
        fn put(&mut self, b: &[u8]) -> Res<()> { for c in b.chunks(1 << 20) { self.sum.feed(c); self.f.write_all(c)? } self.at += b.len() as u64; Ok(()) }
        fn end(&mut self, name: &[u8; 4], size: usize) -> Res<()> {
            let len = (self.at - self.from) / size as u64;
            self.lines.extend(name);
            self.lines.extend((size as u32).to_le_bytes());
            for x in [self.from, len, std::mem::replace(&mut self.sum, Sum::new()).done()] { self.lines.extend(x.to_le_bytes()) }
            self.n += 1;
            let pad = self.at.next_multiple_of(STEP as u64) - self.at;
            self.f.write_all(&vec![0; pad as usize])?;
            self.at += pad;
            self.from = self.at;
            Ok(())
        }
        fn whole<T: Plain>(&mut self, name: &[u8; 4], x: &[T]) -> Res<()> { self.put(bytes_of(x))?; self.end(name, size_of::<T>()) }
    }

    /// Разложить память в файл.
    fn fold(m: &Memory, path: &Path) -> Res<()> {
        let mut o = Out { f: std::io::BufWriter::with_capacity(1 << 20, fs::File::create(path)?), at: STEP as u64, sum: Sum::new(), from: STEP as u64, lines: vec![], n: 0 };
        o.f.write_all(&vec![0; STEP])?;
        let s = &m.store;
        o.whole(b"bend", &s.body_end)?; o.whole(b"body", &s.body)?; o.whole(b"shlf", &s.shelf)?; o.whole(b"size", &s.size)?; o.whole(b"hash", &s.hash)?;
        o.whole(b"tabl", &s.table)?; o.whole(b"uphd", &s.up_head)?; o.whole(b"upnx", &s.up_next)?; o.whole(b"uppr", &s.up_parent)?;
        o.whole(b"row ", &m.row)?; o.whole(b"busy", &m.busy.words)?; o.whole(b"cnt ", &m.count)?; o.whole(b"plac", &m.places)?;
        let (mut ends, mut b, mut n) = (Vec::with_capacity(s.len()), vec![], 0u64);
        for id in 0..s.len() as Id {
            b.clear();
            m.pack_places(id, &mut b);
            o.put(&b)?;
            n += b.len() as u64;
            ends.push(n);
        }
        o.end(b"post", 1)?;
        o.whole(b"pend", &ends)?;
        drop(ends);
        // Разборы пишутся подряд: брошенные при переучивании не попадают.
        let (mut at, mut n) = (vec![0u32; s.len()], 0u32);
        for (id, v) in m.splits() {
            o.put(&(v.len() as u32).to_le_bytes())?;
            o.put(bytes_of(v))?;
            at[id as usize] = n + 1;
            n += v.len() as u32 + 1;
        }
        o.end(b"splt", 4)?;
        o.whole(b"spat", &at)?;
        o.whole(b"uses", &m.uses)?; o.whole(b"dens", &m.dense)?; o.whole(b"kinh", &m.kin_head)?; o.whole(b"kinn", &m.kin_next)?;
        o.whole(b"hdtb", &m.head_tab)?; o.whole(b"hdnx", &m.head_next)?;
        let mut w = W::default();
        for x in [m.used as u32, (m.used >> 32) as u32, m.densed as u32, (m.densed >> 32) as u32, m.heads, m.words, m.busy.len as u32] { w.u(x) }
        w.u(m.pieces.len() as u32);
        for p in &m.pieces {
            w.b(p.name.as_bytes());
            for x in [p.start, p.end, p.bytes, p.rule, p.seen, p.born, p.hash as u32, (p.hash >> 32) as u32] { w.u(x) }
        }
        w.u(m.rules.len() as u32);
        for r in &m.rules { w.b(&r.signs); w.v(&r.edges); w.v(&r.seen); w.u(r.kind as u32); w.u(r.debt) }
        let mut tw: Vec<_> = m.twin.iter().collect();
        tw.sort();
        w.u(tw.len() as u32);
        for (a, b) in tw { w.u(*a); w.v(b) }
        o.whole(b"meta", &w.0)?;
        let mut top = MAGIC.to_vec();
        top.extend(LAID.to_le_bytes());
        top.extend(o.n.to_le_bytes());
        top.extend(&o.lines);
        let mut sum = Sum::new();
        sum.feed(&top);
        top.extend(sum.done().to_le_bytes());
        assert!(top.len() <= STEP);
        o.f.flush()?;
        let mut f = o.f.into_inner().map_err(|e| Error::Io(e.to_string()))?;
        std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(0))?;
        f.write_all(&top)?;
        f.sync_all()?;
        Ok(())
    }

    /// Открыть память на месте. `check`: сверить суммы, для этого файл один раз
    /// прочитывается насквозь, но в памяти программы не остаётся.
    fn unfold(path: &Path, check: bool) -> Res<Memory> {
        use std::io::Read;
        let mut f = fs::File::open(path)?;
        let mut top = vec![0; STEP];
        f.read_exact(&mut top).map_err(|_| SHORT)?;
        let mut r = R(&top);
        r.b(8)?;
        if r.u()? != LAID { return Err(Error::Damaged("файл из более новой версии")) }
        let n = r.u()? as usize;
        let mut sum = Sum::new();
        let end = 16 + n.min(STEP) * LINE;
        sum.feed(top.get(..end).ok_or(SHORT)?);
        if top.get(end..end + 8) != Some(&sum.done().to_le_bytes()[..]) { return Err(Error::Damaged("контрольная сумма не сошлась")) }
        let long = |r: &mut R| -> Res<u64> { Ok(u64::from_le_bytes(r.b(8)?.try_into().unwrap())) };
        let mut lines = HashMap::new();
        for _ in 0..n {
            let name: [u8; 4] = r.b(4)?.try_into().unwrap();
            let size = r.u()? as usize;
            let (off, len, want) = (long(&mut r)?, long(&mut r)?, long(&mut r)?);
            if check {
                std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(off))?;
                let (mut left, mut sum, mut b) = (len.checked_mul(size as u64).ok_or(SHORT)?, Sum::new(), vec![0; 1 << 20]);
                while left > 0 {
                    let k = left.min(b.len() as u64) as usize;
                    f.read_exact(&mut b[..k]).map_err(|_| SHORT)?;
                    sum.feed(&b[..k]);
                    left -= k as u64;
                }
                if sum.done() != want { return Err(Error::Damaged("контрольная сумма не сошлась")) }
            }
            lines.insert(name, (size, off, len as usize));
        }
        fn get<T: Plain>(f: &fs::File, l: &HashMap<[u8; 4], (usize, u64, usize)>, name: &[u8; 4]) -> Res<Array<T>> {
            match l.get(name) { Some(&(size, off, len)) if size == size_of::<T>() => Array::map(f, off, len).map_err(|_| SHORT), _ => Err(Error::Damaged("нет раздела")) }
        }
        macro_rules! part { ($n:literal) => { get(&f, &lines, $n)? } }
        let mut m = Memory::new();
        m.store = Store {
            body_end: part!(b"bend"), body: part!(b"body"), shelf: part!(b"shlf"), size: part!(b"size"), hash: part!(b"hash"),
            table: part!(b"tabl"), up_head: part!(b"uphd"), up_next: part!(b"upnx"), up_parent: part!(b"uppr"),
        };
        m.row = part!(b"row "); m.busy.words = part!(b"busy"); m.count = part!(b"cnt "); m.places = part!(b"plac");
        m.post = part!(b"post"); m.post_end = part!(b"pend"); m.split_body = part!(b"splt"); m.split_at = part!(b"spat");
        m.uses = part!(b"uses"); m.dense = part!(b"dens"); m.kin_head = part!(b"kinh"); m.kin_next = part!(b"kinn");
        m.head_tab = part!(b"hdtb"); m.head_next = part!(b"hdnx");
        m.sealed = m.row.len() as u32;
        let meta: Array<u8> = part!(b"meta");
        let mut d = R(&meta);
        m.used = d.u()? as u64 | (d.u()? as u64) << 32;
        m.densed = d.u()? as u64 | (d.u()? as u64) << 32;
        (m.heads, m.words, m.busy.len) = (d.u()?, d.u()?, d.u()? as usize);
        for _ in 0..d.u()? {
            let name = String::from_utf8_lossy(d.bs()?).into_owned();
            let mut x = [0; 8];
            for y in &mut x { *y = d.u()? }
            m.pieces.push(Piece { name, start: x[0], end: x[1], bytes: x[2], rule: x[3], seen: x[4], born: x[5], hash: x[6] as u64 | (x[7] as u64) << 32 });
        }
        for _ in 0..d.u()? { m.rules.push(Rule { signs: d.bs()?.try_into().map_err(|_| SHORT)?, edges: d.v()?, seen: d.v()?, kind: d.u()? as u8, debt: d.u()? }) }
        for _ in 0..d.u()? { let k = d.u()?; m.twin.insert(k, d.v()?); }
        let n = m.store.len();
        let ok = n >= 256 && [m.store.body_end.len(), m.store.shelf.len(), m.store.hash.len(), m.store.up_head.len(), m.count.len(), m.places.len(), m.post_end.len(),
            m.split_at.len(), m.uses.len(), m.dense.len(), m.head_next.len()].iter().all(|&x| x == n)
            && m.store.table.len().is_power_of_two() && m.head_tab.len().is_power_of_two() && m.busy.len == m.row.len()
            && m.pieces.iter().all(|p| p.start <= p.end && (p.end as usize) < m.row.len() && (p.rule as usize) < m.rules.len());
        if !ok { return Err(Error::Damaged("разделы не согласованы")) }
        Ok(m)
    }

    /// Брать память так, чтобы её было легко отдать: крупные черновики отдельно,
    /// мелкие из одного места. Зовётся один раз, в начале программы.
    pub fn be_thrifty() {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        {
            extern "C" { fn mallopt(what: i32, value: i32) -> i32; }
            // SAFETY: настройка распределителя: порог отдельных кусков и число
            // мест. Отказ безвреден.
            unsafe { mallopt(-3, 256 << 10); mallopt(-8, 1); }
        }
    }
    /// Вернуть системе черновики, оставшиеся после работы.
    pub fn give_back() {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        {
            extern "C" { fn malloc_trim(pad: usize) -> i32; }
            // SAFETY: вызов без условий, занятой памяти не касается.
            unsafe { malloc_trim(0); }
        }
    }

    pub struct Disk { dir: PathBuf, log: fs::File, pub mem: Memory, pub replayed: usize, times: Times }

    impl Disk {
        pub fn dir(&self) -> &Path { &self.dir }
        pub fn open(dir: impl AsRef<Path>) -> Res<Disk> {
            let dir = dir.as_ref().to_path_buf();
            fs::create_dir_all(&dir)?;
            // Одну папку держит одна программа. Замок снимается сам, даже если
            // программа упала. Где замков нет, работаем без него.
            let path = dir.join("journal.ax");
            let mut log = fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path)?;
            if let Err(fs::TryLockError::WouldBlock) = log.try_lock() { return Err(Error::Busy) }
            let snap = dir.join("snapshot.ax");
            let (mut mem, old) = if !snap.exists() { (Memory::new(), false) } else {
                let mut top = [0; 12];
                std::io::Read::read_exact(&mut fs::File::open(&snap)?, &mut top).map_err(|_| SHORT)?;
                if top[..8] == *MAGIC && top[8..] == LAID.to_le_bytes() { (unfold(&snap, true)?, false) } else { (Memory::load(&fs::read(&snap)?)?, true) }
            };
            let raw = fs::read(&path)?;
            let (mut r, mut good, mut replayed) = (R(&raw), 0, 0);
            loop {
                let Ok(len) = r.u() else { break };
                let (Ok(sum), Ok(d)) = (r.b(8), r.b(len as usize)) else { break };
                if fnv(d).to_le_bytes() != sum { break }
                let mut d = R(d);
                let (Ok(n), Ok(b)) = (d.bs(), d.bs()) else { break };
                let kind = d.u().ok().map(|k| k as u8);
                // Кусок, уже попавший в снимок, второй раз не считается.
                if !mem.pieces.iter().any(|p| p.hash == fnv(b) && p.bytes as usize == b.len()) { mem.ingest_as(&String::from_utf8_lossy(n), b, kind)?; replayed += 1 }
                good = raw.len() - r.0.len();
            }
            log.set_len(good as u64)?;
            std::io::Seek::seek(&mut log, std::io::SeekFrom::End(0))?;
            drop(raw);
            let mut d = Disk { times: Times::new(&dir), dir, log, mem, replayed };
            // Прежний вид снимка сразу переписывается новым.
            if old { d.checkpoint()? }
            Ok(d)
        }
        /// Сначала журнал, потом память.
        pub fn ingest(&mut self, name: &str, bytes: &[u8], kind: Option<u8>) -> Res<Report> {
            let mut head = W::default();
            head.b(name.as_bytes()); head.u(bytes.len() as u32);
            let mut tail = W::default();
            if let Some(k) = kind { tail.u(k as u32) }
            let parts = [&head.0[..], bytes, &tail.0];
            let mut w = W::default();
            w.u(parts.iter().map(|p| p.len()).sum::<usize>() as u32); w.0.extend(fnv_of(&parts).to_le_bytes());
            let was = self.log.metadata()?.len();
            self.log.write_all(&w.0)?;
            for p in parts { self.log.write_all(p)? }
            self.log.sync_data()?;
            let r = self.mem.ingest_as(name, bytes, kind);
            if !matches!(&r, Ok(r) if !r.again) { self.log.set_len(was)?; std::io::Seek::seek(&mut self.log, std::io::SeekFrom::End(0))?; }
            if let Ok(r) = &r { self.times.note(if r.again { What::Again } else { What::Read }, self.mem.pieces[r.piece].hash, r.born.iter().map(|&x| x as u64).sum()) }
            r
        }
        /// Новый снимок пишется рядом и подменяет старый одним движением.
        pub fn checkpoint(&mut self) -> Res<()> { self.write_snapshot()?; self.take_snapshot() }
        /// Долгая половина: записать снимок рядом. Память при этом можно читать.
        pub fn write_snapshot(&self) -> Res<()> { fold(&self.mem, &self.dir.join("snapshot.tmp")) }
        /// Быстрая половина: подменить старый снимок и открыть новый на месте:
        /// всё, что память держала при себе, теперь лежит на диске. Между
        /// половинами ничего нового приниматься не должно.
        pub fn take_snapshot(&mut self) -> Res<()> {
            fs::rename(self.dir.join("snapshot.tmp"), self.dir.join("snapshot.ax"))?;
            self.log.set_len(0)?;
            std::io::Seek::seek(&mut self.log, std::io::SeekFrom::Start(0))?;
            self.rest()
        }
        /// Отпустить всё поднятое с диска. Память остаётся той же, следующий
        /// вопрос поднимет нужное. Только когда всё принятое уже в снимке.
        pub fn rest(&mut self) -> Res<()> {
            let limit = self.mem.limit;
            self.mem = unfold(&self.dir.join("snapshot.ax"), false)?;
            self.mem.limit = limit;
            give_back();
            Ok(())
        }
        /// Всё принятое уже в снимке: в журнале пусто.
        pub fn settled(&self) -> bool { self.log.metadata().is_ok_and(|m| m.len() == 0) && self.dir.join("snapshot.ax").exists() }
        /// Много принято: отложить на диск, не дожидаясь конца.
        pub fn ease(&mut self) -> Res<()> { if self.mem.ram() > HEAVY { self.checkpoint()? } Ok(()) }
        /// Перечитать себя. Новая память по дороге откладывается на диск.
        pub fn reread(&self) -> Res<Memory> {
            let (new, at) = (self.dir.join("reread.tmp"), self.dir.join("reread.ax"));
            let r = self.mem.reread_with(|m| {
                if m.ram() <= HEAVY { return Ok(()) }
                fold(m, &new)?;
                fs::rename(&new, &at)?;
                let limit = m.limit;
                *m = unfold(&at, false)?;
                m.limit = limit;
                Ok(())
            });
            // Открытый файл живёт, пока память им пользуется.
            for f in [new, at] { let _ = fs::remove_file(f); }
            r
        }
    }

    /// Много читателей, один писатель. Читатель держит неизменный снимок и
    /// никогда не ждёт, пока писатель учится.
    pub struct Shared { now: RwLock<Arc<Memory>>, writer: Mutex<Memory> }
    impl Shared {
        pub fn new(m: Memory) -> Self { Shared { now: RwLock::new(Arc::new(m.clone())), writer: Mutex::new(m) } }
        pub fn read(&self) -> Arc<Memory> { self.now.read().unwrap().clone() }
        pub fn ingest(&self, name: &str, bytes: &[u8]) -> Res<Report> {
            let mut w = self.writer.lock().unwrap();
            let r = w.ingest(name, bytes)?;
            let next = Arc::new(w.clone());
            *self.now.write().unwrap() = next;
            Ok(r)
        }
    }
}
