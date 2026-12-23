//! Служба. Паспорт:
//! кто: держит память открытой и отвечает программам по адресу на этом компьютере;
//! принимает: запросы HTTP: вопрос в адресе или в теле, новый файл в теле;
//! отдаёт: JSON, а на вопросы терминала текст;
//! зовёт: api, disk, frames, kinds, memory, sense, sleep, terminal, times;
//! меняет: память и её папку (`read`, `reread`, `save`), чутьё (`learn`), файл `service` с адресом;
//! не делает: не слушает сеть; не стирает и не подменяет память; не отвечает страницам чужих сайтов;
//! при замене: адреса и поля ответов держат внешние программы: их можно добавлять, но не менять.
//!
//! Память лежит на диске, поднимается то, о чём спросили; в тишине служба
//! отпускает поднятое и дремлет до следующего запроса. Если накопилась
//! усталость, дрёма переходит в сон (`sleep`): чутьё учится на новом, вопрос
//! его прерывает. Вопрос о состоянии (`state`) не будит.
//!
//! Спрашивать могут многие сразу. Пишет один: пока файл читается, вопросы ждут.
//! Принятое сразу попадает в журнал, снимок пишется после паузы, и вопросам
//! он почти не мешает.

use crate::{api, disk::{give_back, Disk}, frames::Frames, kinds, memory::{Error, Memory}, sense::{self, Sense}, sleep::{self, Night}, terminal, times::Times};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::SeqCst}, Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

pub const PORT: u16 = 7117;
/// Столько ждём тишины, прежде чем писать снимок.
const QUIET: Duration = Duration::from_secs(3);
/// После такой тишины память засыпает: поднятое с диска отпускается.
const FOCUS: Duration = Duration::from_secs(60);
/// Разбуженная не держит недоспанное при себе дольше стольких таких пауз.
const HOLD: u32 = 5;
/// Как часто смотреть, не включили ли в сеть, если от батареи спать рано.
const PEEK: Duration = Duration::from_secs(60);
/// Усталость ещё не сосчитана.
const UNKNOWN: u64 = u64::MAX;
/// Чем занята: на ногах, дремлет, учится во сне.
const AWAKE: u32 = 0;
const RESTS: u32 = 1;
const LEARNS: u32 = 2;
/// Больше стольких запросов сразу не берём.
const CROWD: usize = 64;
const BODY: usize = 1 << 28;
const HEAD: u64 = 16 * 1024;

pub struct Service { disk: RwLock<Disk>, sense: Mutex<Option<Arc<Sense>>>, frames: Mutex<Option<Arc<Frames>>>, writer: Mutex<()>, dir: PathBuf, dirty: AtomicU64, saved: AtomicU64, stop: AtomicBool, busy: AtomicUsize, work: AtomicUsize, night: Mutex<Option<Night>>, tired: AtomicU64, phase: AtomicU32, woken: Mutex<Option<Instant>>, turn: AtomicU64, power: fn() -> bool, asked: AtomicU64, bell: (Mutex<()>, Condvar), focus: Duration }

struct Ask { method: String, path: String, query: Vec<(String, String)>, body: Vec<u8> }
struct Reply { code: u16, kind: &'static str, body: Vec<u8> }
fn json(code: u16, b: impl Into<Vec<u8>>) -> Reply { Reply { code, kind: "application/json; charset=utf-8", body: b.into() } }
fn fail(code: u16, t: &str) -> Reply { json(code, api::error(t)) }
fn lost<T>(_: T) -> Reply { fail(500, "прежняя запись сорвалась, службу нужно перезапустить: принятое лежит в журнале") }

impl Service {
    pub fn new(disk: Disk) -> Self {
        let dir = disk.dir().canonicalize().unwrap_or_else(|_| disk.dir().into());
        // Досчитанное из журнала ещё не в снимке.
        let dirty = AtomicU64::new((disk.replayed > 0) as u64);
        Service { disk: RwLock::new(disk), sense: Mutex::new(None), frames: Mutex::new(None), writer: Mutex::new(()), dir, dirty, saved: AtomicU64::new(0), stop: AtomicBool::new(false), busy: AtomicUsize::new(0), work: AtomicUsize::new(0), night: Mutex::new(None), tired: AtomicU64::new(UNKNOWN), phase: AtomicU32::new(AWAKE), woken: Mutex::new(None), turn: AtomicU64::new(0), power: sleep::plugged, asked: AtomicU64::new(0), bell: (Mutex::new(()), Condvar::new()), focus: FOCUS }
    }
    /// Сколько тишины до сна.
    pub fn focus(mut self, t: Duration) -> Self { self.focus = t; self }
    /// Откуда узнавать, включён ли компьютер в сеть.
    pub fn power(mut self, f: fn() -> bool) -> Self { self.power = f; self }
    /// Работать, пока не попросят остановиться.
    pub fn run(&self, door: TcpListener) -> Result<(), Error> {
        let at = door.local_addr()?;
        std::fs::write(self.dir.join("service"), at.to_string())?;
        std::thread::scope(|s| {
            s.spawn(|| self.keep());
            for c in door.incoming() {
                if self.stop.load(SeqCst) { self.ring(); break }
                let Ok(mut c) = c else { std::thread::sleep(Duration::from_millis(20)); continue };
                if self.busy.fetch_add(1, SeqCst) >= CROWD {
                    self.busy.fetch_sub(1, SeqCst);
                    let _ = send(&mut c, fail(503, "слишком много запросов сразу"));
                    continue;
                }
                s.spawn(move || {
                    self.talk(&mut c);
                    self.busy.fetch_sub(1, SeqCst);
                    // Разбудить дверь, чтобы она увидела просьбу остановиться.
                    if self.stop.load(SeqCst) { let _ = TcpStream::connect(at); }
                });
            }
        });
        let _ = std::fs::remove_file(self.dir.join("service"));
        // Недоспанное ждёт следующего включения.
        if let Some(n) = self.night.lock().ok().and_then(|mut n| n.take()) { if let Err(e) = n.lay() { eprintln!("недоспанное не записано: {e}") } }
        self.save()
    }
    /// Работа в тишине: снимок после паузы, черновики системе, потом сон.
    /// Дремлющая служба не просыпается сама: её будит запрос или розетка,
    /// если от батареи спать было рано.
    fn keep(&self) {
        let (mut seen, mut since) = (0, Instant::now());
        let (mut tidy, mut asleep) = (true, false);
        let mut asked = self.asked.load(SeqCst);
        while !self.stop.load(SeqCst) {
            let d = self.dirty.load(SeqCst);
            let n = self.asked.load(SeqCst);
            if d != seen || n != asked || self.work.load(SeqCst) > 0 { (seen, asked, tidy, asleep) = (d, n, false, false); since = Instant::now(); self.phase.store(AWAKE, SeqCst) }
            let quiet = since.elapsed();
            let saved = d == self.saved.load(SeqCst);
            if !saved && quiet >= QUIET.min(self.focus) {
                match self.save() { Ok(()) => tidy = true, Err(e) => { eprintln!("снимок не записан: {e}"); since = Instant::now() } }
            } else if !tidy && quiet >= QUIET {
                give_back();
                tidy = true;
            } else if saved && quiet >= self.focus && (!asleep || self.due()) {
                // После сна усталость считается заново: пока спала, могло прийти новое.
                if self.due() { self.phase.store(LEARNS, SeqCst); self.dream(asked); continue }
                if let (Ok(_one), Ok(mut disk)) = (self.writer.lock(), self.disk.write()) {
                    // Пока брали замки, могли принять новое.
                    if self.dirty.load(SeqCst) == self.saved.load(SeqCst) && disk.settled() { if let Err(e) = disk.rest() { eprintln!("сон не удался: {e}") } }
                }
                if let Ok(mut s) = self.sense.lock() { *s = None }
                if let Ok(mut f) = self.frames.lock() { *f = None }
                asleep = true;
                self.phase.store(RESTS, SeqCst);
            }
            // Разбудили надолго: недоспанное на диск, чтобы не занимать память.
            if quiet < self.focus && self.woken.lock().is_ok_and(|w| w.is_some_and(|w| w.elapsed() > self.focus * HOLD)) { self.lay() }
            let Ok(bell) = self.bell.0.lock() else { return };
            if self.asked.load(SeqCst) != asked || self.stop.load(SeqCst) { continue }
            let tired = self.tired.load(SeqCst);
            let tired = tired != UNKNOWN && tired >= sleep::TIRED;
            if asleep && !tired { drop(self.bell.1.wait(bell)) } else { drop(self.bell.1.wait_timeout(bell, if asleep { PEEK } else { Duration::from_millis(200) })) }
        }
    }
    /// Пора ли спать. Усталость считается один раз после каждой перемены.
    fn due(&self) -> bool { self.night.lock().is_ok_and(|n| n.is_some()) || sleep::due(self.fatigue(), (self.power)()) }
    fn fatigue(&self) -> u64 {
        match self.tired.load(SeqCst) {
            UNKNOWN => {
                let d = self.dirty.load(SeqCst);
                let t = self.disk.read().map_or(0, |disk| sleep::fatigue(&self.dir, &disk.mem));
                if self.dirty.load(SeqCst) == d { self.tired.store(t, SeqCst) }
                t
            }
            t => t,
        }
    }
    /// Спать, пока не спросят. Память читается только в начале, поэтому приём
    /// и вопросы сна не ждут.
    fn dream(&self, asked: u64) {
        let Ok(mut night) = self.night.lock() else { return };
        if night.is_none() { *night = self.begin() }
        let Some(n) = night.as_mut() else { self.tired.store(0, SeqCst); return };
        let wake = |s: &sense::Study| { self.show(s); self.asked.load(SeqCst) != asked || self.stop.load(SeqCst) };
        let done = std::thread::scope(|s| s.spawn(|| { sleep::yield_to_others(); n.go(wake) }).join());
        let Ok(done) = done else {
            // Учёба сорвалась: прежнее чутьё цело, пробовать снова по кругу незачем.
            eprintln!("сон сорвался, чутьё осталось прежним");
            *night = None;
            self.tired.store(0, SeqCst);
            return;
        };
        if !done { if let Ok(mut w) = self.woken.lock() { *w = Some(Instant::now()) } return }
        if let Err(e) = self.wake_up(&mut night) { eprintln!("выученное не записано: {e}"); self.tired.store(0, SeqCst) }
    }
    fn begin(&self) -> Option<Night> {
        let _one = self.writer.lock().ok()?;
        self.disk.read().ok().and_then(|d| Night::begin(&self.dir, &d.mem))
    }
    /// Выспалась: чутьё в файл, усталость пересчитать.
    fn wake_up(&self, night: &mut Option<Night>) -> Result<(), Error> {
        if let Ok(mut w) = self.woken.lock() { *w = None }
        let Some(n) = night.take() else { return Ok(()) };
        let new = n.end()?;
        if let Ok(mut s) = self.sense.lock() { *s = Some(Arc::new(new)) }
        self.tired.store(UNKNOWN, SeqCst);
        Ok(())
    }
    fn lay(&self) {
        if let Ok(mut w) = self.woken.lock() { *w = None }
        if let Some(n) = self.night.lock().ok().and_then(|mut n| n.take()) { if let Err(e) = n.lay() { eprintln!("недоспанное не записано: {e}") } give_back() }
    }
    fn show(&self, s: &sense::Study) { self.turn.store((s.round as u64) << 32 | s.rounds as u64, SeqCst) }
    fn state(&self) -> Reply {
        let turn = self.turn.load(SeqCst);
        let last = match Times::new(&self.dir).all() { Ok(t) => t, Err(e) => return fail(500, &e.to_string()) };
        let now = ["awake", "rests", "learns"][self.phase.load(SeqCst) as usize];
        json(200, api::state(now, (turn >> 32) as usize, turn as u32 as usize, self.fatigue(), (self.power)(), &last))
    }
    fn ring(&self) {
        let _bell = self.bell.0.lock();
        self.asked.fetch_add(1, SeqCst);
        self.bell.1.notify_all();
    }
    fn save(&self) -> Result<(), Error> {
        let bad = |_| Error::Damaged("прежняя запись сорвалась");
        let _one = self.writer.lock().map_err(|_| bad(()))?;
        let d = self.dirty.load(SeqCst);
        if d == self.saved.load(SeqCst) { return Ok(()) }
        self.disk.read().map_err(|_| bad(()))?.write_snapshot()?;
        self.disk.write().map_err(|_| bad(()))?.take_snapshot()?;
        self.saved.store(d, SeqCst);
        Ok(())
    }

    /// Чутьё лежит в файле и поднимается, когда о нём вспомнили.
    fn sense(&self) -> Result<Option<Arc<Sense>>, Error> {
        let mut s = self.sense.lock().map_err(|_| Error::Damaged("прежняя запись сорвалась"))?;
        if s.is_none() { *s = Sense::load(&self.dir.join(sense::FILE))?.map(Arc::new) }
        Ok(s.clone())
    }
    /// Узоры собираются при первом вопросе о них и дополняются после чтения.
    fn frames(&self, m: &Memory) -> Result<Arc<Frames>, Error> {
        let mut f = self.frames.lock().map_err(|_| Error::Damaged("прежняя запись сорвалась"))?;
        if !f.as_ref().is_some_and(|f| f.fresh(m)) { *f = Some(Arc::new(Frames::of(&self.dir, m)?)) }
        Ok(f.clone().unwrap())
    }
    /// Учиться сейчас, не дожидаясь тишины. Вопросы и приём этого не ждут.
    fn learn(&self) -> Reply {
        // Уснувшая сама проснётся от этого запроса и уступит начатое.
        let Ok(mut night) = self.night.lock() else { return lost(()) };
        while { if night.is_none() { *night = self.begin() } night.is_some() } {
            night.as_mut().unwrap().go(|s| { self.show(s); self.stop.load(SeqCst) });
            if self.stop.load(SeqCst) { return fail(503, "служба останавливается") }
            if let Err(e) = self.wake_up(&mut night) { return fail(500, &e.to_string()) }
        }
        match self.sense() {
            Ok(Some(s)) => json(200, format!("{{\"texts\":{},\"knows\":{}}}", s.learned.len(), s.len())),
            Ok(None) => fail(400, "учиться не на чем: нужен связный текст"),
            Err(e) => fail(500, &e.to_string()),
        }
    }

    fn talk(&self, c: &mut TcpStream) {
        let _ = c.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = c.set_write_timeout(Some(Duration::from_secs(30)));
        let r = match hear(c) {
            // О состоянии можно спрашивать спящую: это её не будит.
            Ok(a) if matches!(a.path.trim_matches('/'), "state" | "") || (a.path == "/terminal" && a.body == b"state") => self.answer(&a),
            Ok(a) => { self.work.fetch_add(1, SeqCst); self.ring(); let r = self.answer(&a); self.work.fetch_sub(1, SeqCst); self.ring(); r }
            Err(r) => r,
        };
        let _ = send(c, r);
    }
    fn answer(&self, a: &Ask) -> Reply {
        let get = |k: &str| a.query.iter().find(|x| x.0 == k).map(|x| x.1.as_str());
        let post = a.method == "POST";
        let cmd = a.path.trim_matches('/');
        match cmd {
            "" => match self.disk.read() { Ok(d) => json(200, api::about(&d.mem, &self.dir.to_string_lossy())), Err(e) => lost(e) },
            "read" | "reread" | "learn" | "save" | "stop" | "terminal" if !post => fail(405, "нужен POST"),
            "read" => {
                let Some(name) = get("name").filter(|n| !n.is_empty()) else { return fail(400, "нужно имя: /read?name=книга.txt") };
                let kind = match get("as") { None => None, Some(k) => match kinds::by_name(k) { Some(k) => Some(k), None => return fail(400, "не знаю такого типа данных") } };
                let Ok(_one) = self.writer.lock() else { return lost(()) };
                let mut d = match self.disk.write() { Ok(d) => d, Err(e) => return lost(e) };
                match d.ingest(name, &a.body, kind) {
                    Ok(r) => {
                        if !r.again { self.dirty.fetch_add(1, SeqCst); self.tired.store(UNKNOWN, SeqCst) }
                        // Много принято подряд: отложить, не дожидаясь тишины.
                        if let Err(e) = d.ease() { eprintln!("снимок не записан: {e}") }
                        json(200, api::report(&r))
                    }
                    Err(e @ (Error::Empty | Error::TooBig | Error::Full { .. })) => fail(400, &e.to_string()),
                    Err(e) => fail(500, &e.to_string()),
                }
            }
            "reread" => {
                let Ok(one) = self.writer.lock() else { return lost(()) };
                // Новая память строится рядом, прежняя пока отвечает.
                let new = match self.disk.read() { Ok(d) => d.reread(), Err(e) => return lost(e) };
                let n = match new { Ok(m) => { let n = m.pieces.len(); match self.disk.write() { Ok(mut d) => d.mem = m, Err(e) => return lost(e) } n } Err(e) => return fail(500, &e.to_string()) };
                self.dirty.fetch_add(1, SeqCst);
                drop(one);
                match self.save() { Ok(()) => json(200, format!("{{\"pieces\":{n}}}")), Err(e) => fail(500, &e.to_string()) }
            }
            "learn" => self.learn(),
            "state" => self.state(),
            "path" => {
                let (Some(from), Some(goal)) = (get("from"), get("goal")) else { return fail(400, "нужны начало и цель: /path?from=…&goal=…") };
                match self.disk.read() { Ok(d) => json(200, api::path(&d.mem, from, goal)), Err(e) => lost(e) }
            }
            "pattern" => {
                let text = if post { String::from_utf8_lossy(&a.body).into_owned() } else { get("q").unwrap_or("").into() };
                match self.disk.read() { Ok(d) => match self.frames(&d.mem) { Ok(f) => json(200, api::pattern(&d.mem, &f, &text)), Err(e) => fail(500, &e.to_string()) }, Err(e) => lost(e) }
            }
            "weigh" => {
                let text = String::from_utf8_lossy(&a.body);
                let v: Vec<&str> = a.query.iter().filter(|x| x.0 == "v").map(|x| x.1.as_str()).chain(text.lines().filter(|l| !l.trim().is_empty())).collect();
                let Some(goal) = get("goal").filter(|_| !v.is_empty()) else { return fail(400, "нужны цель и варианты: /weigh?goal=…&v=…&v=… или варианты строками в теле") };
                let s = match self.sense() { Ok(s) => s, Err(e) => return fail(500, &e.to_string()) };
                match self.disk.read() { Ok(d) => json(200, api::weigh(&d.mem, s.as_deref(), goal, &v)), Err(e) => lost(e) }
            }
            "save" => match self.save() { Ok(()) => json(200, "{}"), Err(e) => fail(500, &e.to_string()) },
            "stop" => match self.save() { Ok(()) => { self.stop.store(true, SeqCst); json(200, "{}") } Err(e) => fail(500, &e.to_string()) },
            "terminal" => {
                let mut w = std::str::from_utf8(&a.body).unwrap_or("").split('\0').map(String::from);
                let cmd = w.next().unwrap_or_default();
                let w: Vec<String> = w.collect();
                if cmd == "state" {
                    let now = match self.phase.load(SeqCst) { LEARNS => { let t = self.turn.load(SeqCst); format!("спит и учится: круг {} из {}", (t >> 32) + 1, t as u32) } RESTS => "дремлет".into(), _ => "на ногах".into() };
                    let t = match Times::new(&self.dir).all() { Ok(t) => t, Err(e) => return fail(500, &e.to_string()) };
                    let f = self.fatigue();
                    return match self.disk.read() { Ok(d) => Reply { code: 200, kind: "text/plain; charset=utf-8", body: terminal::state(&d.mem, &now, f, (self.power)(), &t).into() }, Err(e) => lost(e) }
                }
                if cmd == "pattern" {
                    return match self.disk.read() { Ok(d) => match self.frames(&d.mem) { Ok(f) => Reply { code: 200, kind: "text/plain; charset=utf-8", body: terminal::pattern(&d.mem, &f, &w).into() }, Err(e) => fail(500, &e.to_string()) }, Err(e) => lost(e) }
                }
                let s = if cmd == "weigh" { match self.sense() { Ok(s) => s, Err(e) => return fail(500, &e.to_string()) } } else { None };
                match self.disk.read() {
                    Ok(d) => match terminal::answer(&d.mem, &cmd, &w).or_else(|| terminal::toward(&d.mem, s.as_deref(), &cmd, &w)) {
                        Some(t) => Reply { code: 200, kind: "text/plain; charset=utf-8", body: t.into() },
                        None => fail(404, "не знаю такой команды"),
                    },
                    Err(e) => lost(e),
                }
            }
            _ => {
                let arg = if post { &a.body[..] } else { get("q").unwrap_or("").as_bytes() };
                match self.disk.read() { Ok(d) => self.look(&d.mem, cmd, arg), Err(e) => lost(e) }
            }
        }
    }
    /// Снимок целиком наружу не отдаётся: он лежит в папке памяти.
    fn look(&self, m: &Memory, cmd: &str, arg: &[u8]) -> Reply {
        match Some(cmd).filter(|c| *c != "save").and_then(|c| api::look(m, c, arg)) { Some(b) => json(200, b), None => fail(404, "нет такой команды") }
    }
}

fn hear(c: &mut TcpStream) -> Result<Ask, Reply> {
    let bad = |t: &str| fail(400, t);
    let mut r = BufReader::new(c.try_clone().map_err(|_| bad("обрыв"))?);
    let mut head = r.by_ref().take(HEAD);
    let mut line = || -> Result<String, Reply> {
        let mut l = vec![];
        head.read_until(b'\n', &mut l).map_err(|_| bad("обрыв"))?;
        if l.pop() != Some(b'\n') { return Err(bad("непонятный запрос")) }
        if l.last() == Some(&b'\r') { l.pop(); }
        String::from_utf8(l).map_err(|_| bad("непонятный запрос"))
    };
    let first = line()?;
    let mut w = first.split(' ');
    let (Some(method), Some(url), Some(_)) = (w.next(), w.next(), w.next()) else { return Err(bad("непонятный запрос")) };
    let (mut len, mut wait, mut host) = (0usize, false, false);
    loop {
        let l = line()?;
        if l.is_empty() { break }
        let (k, v) = l.split_once(':').ok_or_else(|| bad("непонятный запрос"))?;
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "content-length" => len = v.parse().map_err(|_| bad("непонятная длина"))?,
            "transfer-encoding" => return Err(fail(411, "нужна длина тела (Content-Length)")),
            "expect" => wait = true,
            // Чужой сайт, открытый в браузере, не должен доставать до памяти.
            "host" => { if !local(v) { return Err(fail(403, "служба отвечает только этому компьютеру")) } host = true }
            "origin" => if !v.strip_prefix("http://").is_some_and(local) { return Err(fail(403, "чужой странице служба не отвечает")) },
            _ => {}
        }
    }
    if !host { return Err(bad("нужен Host")) }
    if !matches!(method, "GET" | "POST") { return Err(fail(405, "есть GET и POST")) }
    if len > BODY { return Err(fail(413, "кусок слишком велик")) }
    if wait { let _ = c.write_all(b"HTTP/1.1 100 Continue\r\n\r\n"); }
    let mut body = vec![];
    r.take(len as u64).read_to_end(&mut body).map_err(|_| bad("обрыв"))?;
    if body.len() != len { return Err(bad("тело оборвано")) }
    let (path, q) = url.split_once('?').unwrap_or((url, ""));
    let query = q.split('&').filter(|x| !x.is_empty()).map(|x| { let (k, v) = x.split_once('=').unwrap_or((x, "")); (plain(k), plain(v)) }).collect();
    Ok(Ask { method: method.into(), path: path.into(), query, body })
}
fn local(h: &str) -> bool {
    let name = match h.rsplit_once(':') { Some((n, p)) if p.bytes().all(|b| b.is_ascii_digit()) => n, _ => h };
    matches!(name, "127.0.0.1" | "localhost")
}
fn plain(s: &str) -> String {
    let (b, mut o, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex { Some(x) => { o.push(x); i += 3 } None => { o.push(if b[i] == b'+' { b' ' } else { b[i] }); i += 1 } }
    }
    String::from_utf8_lossy(&o).into_owned()
}
fn send(c: &mut TcpStream, r: Reply) -> std::io::Result<()> {
    let name = match r.code { 200 => "OK", 400 => "Bad Request", 403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed", 411 => "Length Required", 413 => "Content Too Large", 503 => "Service Unavailable", _ => "Internal Server Error" };
    c.write_all(format!("HTTP/1.1 {} {name}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n", r.code, r.kind, r.body.len()).as_bytes())?;
    c.write_all(&r.body)?;
    c.flush()
}

/// Занять адрес. Слушается только этот компьютер.
pub fn door(port: u16) -> std::io::Result<TcpListener> { TcpListener::bind((Ipv4Addr::LOCALHOST, port)) }

// ---------- со стороны терминала ----------

/// Работающая служба этой папки.
pub struct Client { at: String }
impl Client {
    /// Есть ли служба у этой папки. Файл мог остаться от упавшей: она не ответит.
    pub fn find(dir: impl AsRef<Path>) -> Option<Client> {
        let dir = dir.as_ref().canonicalize().ok()?;
        let c = Client { at: std::fs::read_to_string(dir.join("service")).ok()? };
        let (code, b) = c.ask("", &[]).ok()?;
        let b = String::from_utf8_lossy(&b).into_owned();
        (code == 200 && b.contains(&format!("\"dir\":{}", api::text(&dir.to_string_lossy())))).then_some(c)
    }
    pub fn at(&self) -> &str { &self.at }
    /// Спросить: путь с вопросом и тело. Отдаёт код ответа и тело ответа.
    pub fn ask(&self, path: &str, body: &[u8]) -> std::io::Result<(u16, Vec<u8>)> {
        let broken = || std::io::Error::other("служба ответила непонятно");
        let mut c = TcpStream::connect(&self.at)?;
        c.write_all(format!("POST /{path} HTTP/1.1\r\nHost: {}\r\nContent-Length: {}\r\n\r\n", self.at, body.len()).as_bytes())?;
        c.write_all(body)?;
        let mut o = vec![];
        c.read_to_end(&mut o)?;
        let k = o.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(broken)?;
        let code = std::str::from_utf8(&o[..k]).ok().and_then(|h| h.split(' ').nth(1)).and_then(|c| c.parse().ok()).ok_or_else(broken)?;
        Ok((code, o.split_off(k + 4)))
    }
}
/// Слово, безопасное внутри адреса.
pub fn wrap(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
