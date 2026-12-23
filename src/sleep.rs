//! Сон. Паспорт:
//! кто: решает, пора ли спать, и во сне доучивает чутьё на новом;
//! принимает: память, усталость, питание компьютера и просьбу проснуться;
//! отдаёт: выученное чутьё или недоспанное, которое можно продолжить;
//! зовёт: memory, sense, times;
//! меняет: файлы `sense.ax` и `sense.part`; память не меняет;
//! не делает: не следит за тишиной: это делает служба; не решает, чему учиться: берёт всё новое;
//! при замене: проверка `--example nights`: после сна за сном чутьё судит не хуже, чем выученное сразу на всём.
//!
//! Сон наступает не по часам, а по усталости: сколько нового прочитано с
//! прошлого сна. От сети память спит при малой усталости, от батареи только
//! при большой. Разбуженная отвечает и потом досыпает с того же урока; после
//! выключения с того же круга.

use crate::memory::{Error, Memory};
use crate::sense::{Sense, Study, FILE};
use crate::times::{Times, What};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Недоспанное: черновик чутья.
pub const PART: &str = "sense.part";
/// Усталость в рождённых вещах: с такой спят от сети.
pub const TIRED: u64 = 500;
/// С такой спят и от батареи: примерно одна-две новые книги.
pub const WORN: u64 = 20_000;

/// Пора ли спать, если вокруг тихо.
pub fn due(fatigue: u64, plugged: bool) -> bool { fatigue >= if plugged { TIRED } else { WORN } }

/// Чутьё этой папки: недоспанное, если оно есть, иначе последнее готовое.
fn last(dir: &Path) -> Sense {
    let get = |f: &str| Sense::load(&dir.join(f)).unwrap_or_else(|e| { eprintln!("{f}: {e}"); None });
    get(PART).or_else(|| get(FILE)).unwrap_or_default()
}
/// Сколько нового накопилось с прошлого сна.
pub fn fatigue(dir: &Path, m: &Memory) -> u64 { last(dir).fatigue(m) }

pub struct Night { tired: u64, study: Study, dir: PathBuf, times: Times, spent: Duration }
impl Night {
    /// Уснуть. Пусто, если ничего нового не прочитано. Память нужна только здесь.
    pub fn begin(dir: &Path, m: &Memory) -> Option<Night> {
        let old = last(dir);
        let tired = old.fatigue(m);
        if tired == 0 { return None }
        Some(Night { tired, study: Study::new(old, m, &m.pieces, 1.0), dir: dir.into(), times: Times::new(dir), spent: Duration::ZERO })
    }
    pub fn round(&self) -> usize { self.study.round }
    pub fn rounds(&self) -> usize { self.study.rounds }
    /// Спать, пока не разбудят. Истина значит, что выспалась. Просьба
    /// проверяется после каждого урока, это сотые доли секунды.
    pub fn go(&mut self, mut wake: impl FnMut(&Study) -> bool) -> bool {
        self.times.note(What::Slept, 0, self.tired);
        let t = Instant::now();
        let mut more = true;
        while more && !wake(&self.study) { more = self.study.step() }
        self.spent += t.elapsed();
        if more { self.times.note(What::Woken, 0, (self.rounds() - self.round()) as u64) }
        !more
    }
    /// Выспалась: записать выученное.
    pub fn end(self) -> Result<Sense, Error> {
        let s = self.study.done();
        s.save(&self.dir.join(FILE))?;
        let _ = std::fs::remove_file(self.dir.join(PART));
        self.times.note(What::Rested, 0, self.spent.as_secs());
        Ok(s)
    }
    /// Отложить недоспанное на диск и освободить оперативную память.
    pub fn lay(self) -> Result<(), Error> { self.study.done().save(&self.dir.join(PART)) }
}

/// Уступать процессор всем остальным: только для той нити, что спит.
#[cfg(target_os = "linux")]
pub fn yield_to_others() {
    extern "C" { fn nice(by: i32) -> i32; }
    // SAFETY: вызов без условий; в Linux он касается одной нити.
    unsafe { nice(19); }
}
#[cfg(not(target_os = "linux"))]
pub fn yield_to_others() {}

/// Включён ли компьютер в сеть. Где батареи нет или о питании ничего не
/// известно, считается, что включён.
pub fn plugged() -> bool { plugged_at(Path::new("/sys/class/power_supply")) }
pub fn plugged_at(root: &Path) -> bool {
    let Ok(all) = std::fs::read_dir(root) else { return true };
    let mut battery = false;
    for d in all.flatten() {
        let get = |f: &str| std::fs::read_to_string(d.path().join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
        // Батарея мыши или наушников о самом компьютере не говорит.
        if get("scope") == "Device" { continue }
        if get("type") == "Battery" { battery = true } else if get("online") == "1" { return true }
    }
    !battery
}
