//! Снимок и журнал. Паспорт:
//! кто: хранит память на диске и переживает обрыв записи;
//! принимает: память или новый кусок;
//! отдаёт: память после перезапуска;
//! зовёт: memory, store;
//! меняет: файлы `snapshot.ax` и `journal.ax`;
//! не делает: не решает, что хранить: пишет всё, что принято;
//! при замене: новое кладётся новым разделом; старые файлы обязаны открываться.
//!
//! Снимок: магия, версия, таблица разделов (имя, место, длина, контрольная
//! сумма). Незнакомый раздел пропускается, поэтому новые разделы не ломают
//! старые файлы. Журнал: записи «длина, сумма, имя, байты»; оборванный хвост
//! отбрасывается.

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
        w.v(&self.row); w.b(&self.busy.iter().map(|&b| b as u8).collect::<Vec<_>>()); w.v(&self.count);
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
        let mut keys: Vec<_> = self.split.keys().copied().collect();
        keys.sort_unstable();
        w.u(keys.len() as u32);
        for k in keys { w.u(k); w.v(&self.split[&k]) }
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
        for _ in 0..n {
            let name = r.b(4)?;
            let (off, len) = (r.u()? as usize, r.u()? as usize);
            let sum = u64::from_le_bytes(r.b(8)?.try_into().unwrap());
            let d = off.checked_add(len).and_then(|e| file.get(off..e)).ok_or(SHORT)?;
            if fnv(d) != sum { return Err(Error::Damaged("контрольная сумма не сошлась")) }
            let mut d = R(d);
            match name {
                b"THNG" => { let (e, b) = (d.v()?, d.v()?); m.store = Store::rebuild(&e, &b, d.bs()?).ok_or(Error::Damaged("тела вещей"))?; have |= 1 }
                b"ROW " => { m.row = d.v()?; m.busy = d.bs()?.iter().map(|&b| b != 0).collect(); m.count = d.v()?; have |= 2 }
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
                b"SPLT" => { for _ in 0..d.u()? { let k = d.u()?; m.split.insert(k, d.v()?); } have |= 8 }
                // Раздела нет в файлах первого формата: там все правила слепые.
                b"KIND" => for (r, x) in m.rules.iter_mut().zip(d.v()?.chunks(2)) { r.kind = x[0] as u8; r.debt = x.get(1).copied().unwrap_or(0) },
                _ => {}
            }
        }
        let things = m.store.len() as u32;
        let ok = have == 15 && m.count.len() == things as usize && m.busy.len() == m.row.len()
            && m.row.iter().all(|&x| x == NONE || x < things)
            && m.split.iter().all(|(&k, v)| k < things && v.iter().all(|&p| p < things))
            && m.pieces.iter().all(|p| p.start <= p.end && (p.end as usize) < m.row.len() && (p.rule as usize) < m.rules.len());
        if !ok { return Err(Error::Damaged("разделы не согласованы")) }
        m.derive();
        Ok(m)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use std::{fs, io::Write, path::{Path, PathBuf}, sync::{Arc, Mutex, RwLock}};

    impl From<std::io::Error> for Error { fn from(e: std::io::Error) -> Self { Error::Io(e.to_string()) } }

    pub struct Disk { dir: PathBuf, log: fs::File, pub mem: Memory, pub replayed: usize }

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
            let mut mem = if snap.exists() { Memory::load(&fs::read(&snap)?)? } else { Memory::new() };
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
            Ok(Disk { dir, log, mem, replayed })
        }
        /// Сначала журнал, потом память.
        pub fn ingest(&mut self, name: &str, bytes: &[u8], kind: Option<u8>) -> Res<Report> {
            let mut d = W::default();
            d.b(name.as_bytes()); d.b(bytes);
            if let Some(k) = kind { d.u(k as u32) }
            let mut w = W::default();
            w.u(d.0.len() as u32); w.0.extend(fnv(&d.0).to_le_bytes()); w.0.extend(&d.0);
            let was = self.log.metadata()?.len();
            self.log.write_all(&w.0)?;
            self.log.sync_data()?;
            let r = self.mem.ingest_as(name, bytes, kind);
            if !matches!(&r, Ok(r) if !r.again) { self.log.set_len(was)?; std::io::Seek::seek(&mut self.log, std::io::SeekFrom::End(0))?; }
            r
        }
        /// Новый снимок пишется рядом и подменяет старый одним движением.
        pub fn checkpoint(&mut self) -> Res<()> { self.write_snapshot()?; self.take_snapshot() }
        /// Долгая половина: записать снимок рядом. Память при этом можно читать.
        pub fn write_snapshot(&self) -> Res<()> {
            let tmp = self.dir.join("snapshot.tmp");
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&self.mem.save())?;
            f.sync_all()?;
            Ok(())
        }
        /// Быстрая половина: подменить старый снимок. Между половинами ничего
        /// нового приниматься не должно.
        pub fn take_snapshot(&mut self) -> Res<()> {
            fs::rename(self.dir.join("snapshot.tmp"), self.dir.join("snapshot.ax"))?;
            self.log.set_len(0)?;
            std::io::Seek::seek(&mut self.log, std::io::SeekFrom::Start(0))?;
            Ok(())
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
