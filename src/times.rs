//! Хроника. Паспорт:
//! кто: помнит, когда что случилось: прочитано, уснула, проснулась;
//! принимает: событие в миг, когда оно случилось;
//! отдаёт: события по порядку, время последнего из них;
//! зовёт: memory;
//! меняет: свой файл `times.ax`, только дописывая;
//! не делает: не ищет циклов и не ставит времени тому, что прочитано до неё; память о ней не знает;
//! при замене: записи постоянной длины, новые виды событий можно добавлять, старые менять нельзя.
//!
//! Время пишется дважды: секунды от 1970 года и сдвиг местных часов в минутах.
//! Без сдвига потом не узнать, утро это было или вечер. Прочитанное названо
//! своим содержимым, поэтому перечитывание памяти хронику не портит.

use crate::memory::{fnv, Error};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE: &str = "times.ax";
const MAGIC: &[u8; 8] = b"AXTIMES1";
const LINE: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// Прочитан новый кусок; `much`: сколько вещей родилось.
    Read = 1,
    /// Показано уже знакомое.
    Again = 2,
    /// Уснула; `much`: усталость.
    Slept = 3,
    /// Разбужена, не доспав; `much`: сколько кругов осталось.
    Woken = 4,
    /// Выспалась; `much`: сколько секунд учёбы ушло.
    Rested = 5,
}
/// `what` пуст, если событие записала более новая версия.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment { pub when: u64, pub zone: i32, pub what: Option<What>, pub of: u64, pub much: u64 }
impl Moment {
    /// Местное время словами.
    pub fn text(&self) -> String {
        let t = self.when as i64 + self.zone as i64 * 60;
        let (day, s) = (t.div_euclid(86400), t.rem_euclid(86400));
        // Дни в число, месяц и год: счёт от 1 марта нулевого года.
        let z = day + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
        format!("{:04}-{m:02}-{d:02} {:02}:{:02}", yoe + era * 400 + (m <= 2) as i64, s / 3600, s / 60 % 60)
    }
}

pub struct Times { path: PathBuf }
impl Times {
    pub fn new(dir: &Path) -> Times { Times { path: dir.join(FILE) } }
    /// Записать событие. Хроника не важнее самого дела: если записать не
    /// вышло, об этом говорится, и работа продолжается.
    pub fn note(&self, what: What, of: u64, much: u64) { if let Err(e) = self.put(what, of, much) { eprintln!("хроника не записана: {e}") } }
    fn put(&self, what: What, of: u64, much: u64) -> std::io::Result<()> {
        let when = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut b = vec![];
        b.extend(when.to_le_bytes());
        b.extend(zone(when).to_le_bytes());
        b.extend((what as u32).to_le_bytes());
        b.extend(of.to_le_bytes());
        b.extend(much.to_le_bytes());
        b.extend(fnv(&b).to_le_bytes());
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&self.path)?;
        // Обрыв питания мог оставить полстроки: следующая встаёт на своё место.
        let n = f.metadata()?.len();
        let head = MAGIC.len() as u64;
        if n < head { f.set_len(0)?; f.write_all(MAGIC)? } else if !(n - head).is_multiple_of(LINE as u64) { f.set_len(n - (n - head) % LINE as u64)? }
        f.write_all(&b)?;
        f.sync_data()
    }
    /// Все события по порядку. Испорченная строка пропускается.
    pub fn all(&self) -> Result<Vec<Moment>, Error> {
        let b = match std::fs::read(&self.path) { Ok(b) => b, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]), Err(e) => return Err(Error::Io(e.to_string())) };
        let Some(b) = b.strip_prefix(MAGIC) else { return if b.len() < MAGIC.len() { Ok(vec![]) } else { Err(Error::Damaged("файл хроники")) } };
        let long = |l: &[u8], p: usize| u64::from_le_bytes(l[p..p + 8].try_into().unwrap());
        Ok(b.chunks_exact(LINE).filter(|l| fnv(&l[..32]) == long(l, 32)).map(|l| Moment {
            when: long(l, 0),
            zone: i32::from_le_bytes(l[8..12].try_into().unwrap()),
            what: [What::Read, What::Again, What::Slept, What::Woken, What::Rested].into_iter().find(|w| *w as u32 == u32::from_le_bytes(l[12..16].try_into().unwrap())),
            of: long(l, 16), much: long(l, 24),
        }).collect())
    }
}

/// Сдвиг местных часов от всемирных, в минутах.
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn zone(when: u64) -> i32 {
    #[repr(C)]
    struct Tm { parts: [i32; 9], shift: i64, name: *const u8 }
    extern "C" { fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm; }
    let mut tm = Tm { parts: [0; 9], shift: 0, name: std::ptr::null() };
    // SAFETY: обе ссылки живы на время вызова, вид структуры общий для glibc и musl.
    if unsafe { localtime_r(&(when as i64), &mut tm) }.is_null() { 0 } else { (tm.shift / 60) as i32 }
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn zone(_: u64) -> i32 { 0 }
