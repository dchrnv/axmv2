//! Команды. Паспорт:
//! кто: программа для терминала;
//! принимает: папку памяти, команду и её слова;
//! отдаёт: текст на экран;
//! зовёт: api, disk, frames, kinds, mcp, passport, sense, serve, sleep, terminal, times;
//! меняет: файлы в папке памяти (`read`, `reread`, `learn`); если работает служба, просит об этом её;
//! не делает: не решает, как резать и искать: только зовёт память и печатает;
//! при замене: свободно: на память и другие модули не влияет.
use axmv2::{api, disk::Disk, frames::Frames, kinds, mcp, sense::{self, Sense}, serve, sleep, terminal, times::Times};
use std::time::Instant;

const HELP: &str = "axmv2 <папка> read [--as self|games|dense|json|words] <файлы…> | ask <вопрос> | shelves | make [слово] | reread | new <текст>
axmv2 <папка> path <начало> <цель> | weigh <цель> <варианты…> | learn | state
axmv2 <папка> pattern [слово или фраза] | recall <вопрос> | books
axmv2 <папка> serve [порт] | stop | unit | mcp
axmv2 guide | passport [модуль] | version";

fn die(t: impl std::fmt::Display) -> ! { eprintln!("{t}"); std::process::exit(1) }

/// Длинный ответ могут оборвать, например `| head`: это не ошибка.
fn say(t: &str) { use std::io::Write; let _ = std::io::stdout().write_all(t.as_bytes()); }

fn main() {
    axmv2::disk::be_thrifty();
    let a: Vec<String> = std::env::args().skip(1).collect();
    // Справка памяти не касается.
    match a.first().map(|x| x.as_str()) {
        Some("guide") if a.len() == 1 => { print!("{}", include_str!("../GUIDE.md")); return }
        Some("passport") => {
            let all = axmv2::passport::all();
            match a.get(1) {
                None => print!("{}", axmv2::passport::page()),
                Some(m) => match all.iter().find(|p| p.module == m.trim_end_matches(".rs")) {
                    Some(p) => {
                        println!("{} ({}.rs)", p.title, p.module);
                        for (k, v) in &p.fields { println!("  {k}: {v}") }
                        println!("  его зовут: {}\n\n{}", axmv2::passport::called_by(p.module, &all).join(", "), p.notes);
                    }
                    None => println!("есть модули: {}", all.iter().map(|p| p.module).collect::<Vec<_>>().join(", ")),
                },
            }
            return
        }
        Some("version") if a.len() == 1 => { println!("{}", env!("CARGO_PKG_VERSION")); return }
        _ => {}
    }
    if a.len() < 2 { die(HELP) }
    let (dir, cmd, rest) = (&a[0], a[1].as_str(), &a[2..]);
    if !["read", "ask", "recall", "books", "shelves", "make", "reread", "new", "path", "weigh", "pattern", "learn", "state", "serve", "stop", "unit", "mcp"].contains(&cmd) { die(format!("не знаю такой команды: {cmd}\n{HELP}")) }
    if cmd == "unit" { return unit(dir, rest) }
    if cmd == "mcp" { if let Err(e) = mcp::run(dir.as_ref()) { die(e) } return }
    match (serve::Client::find(dir), cmd) {
        (Some(s), "serve") => println!("служба уже работает: http://{}", s.at()),
        (Some(s), _) => remote(&s, cmd, rest),
        (None, "stop") => println!("служба не работает"),
        (None, _) => local(dir, cmd, rest),
    }
}

/// Тип данных, названный человеком, и остальные слова.
fn kind(rest: &[String]) -> (Option<&str>, &[String]) {
    match rest {
        [k, name, rest @ ..] if k == "--as" => { if kinds::by_name(name).is_none() { die(format!("не знаю такого типа: {name}")) } (Some(name), rest) }
        rest => (None, rest),
    }
}
fn name(f: &str) -> &str { f.rsplit('/').next().unwrap() }

/// Без службы: открыть папку самим.
fn local(dir: &str, cmd: &str, rest: &[String]) {
    let t = Instant::now();
    let mut d = Disk::open(dir).unwrap_or_else(|e| die(e));
    eprintln!("открыто за {:?}, досчитано из журнала кусков: {}", t.elapsed(), d.replayed);
    match cmd {
        "serve" => {
            let port = rest.first().map_or(serve::PORT, |p| p.parse().unwrap_or_else(|_| die("порт это число")));
            let door = serve::door(port).unwrap_or_else(|e| die(format!("адрес 127.0.0.1:{port} занять не удалось ({e}). Другой порт: axmv2 {dir} serve {}", port.saturating_add(1))));
            if let Ok(at) = door.local_addr() { println!("служба работает: http://{at}\nостановить: Ctrl+C или axmv2 {dir} stop") }
            if let Err(e) = serve::Service::new(d).run(door) { die(e) }
        }
        "read" => {
            let (k, files) = kind(rest);
            let mut bad = false;
            for f in files {
                let b = match std::fs::read(f) { Ok(b) => b, Err(e) => { eprintln!("{f}: {e}"); bad = true; continue } };
                let t = Instant::now();
                match d.ingest(name(f), &b, k.and_then(kinds::by_name)) {
                    Ok(r) if r.again => println!("{f}: уже знаю, ничего не родилось ({:?})", t.elapsed()),
                    Ok(r) => println!("{f} ({}): знаков {}, частей {}, слов {}, связок {} ({:?})", kinds::title(d.mem.rules[d.mem.pieces[r.piece].rule as usize].kind), r.born[0], r.born[1], r.born[2], r.born[3], t.elapsed()),
                    Err(e) => { eprintln!("{f}: {e}"); bad = true }
                }
                if let Err(e) = d.ease() { die(e) }
            }
            if let Err(e) = d.checkpoint() { die(e) }
            if bad { std::process::exit(1) }
        }
        "reread" => {
            let t = Instant::now();
            d.mem = d.reread().unwrap_or_else(|e| die(e));
            println!("перечитано кусков: {} ({:?})", d.mem.pieces.len(), t.elapsed());
            if let Err(e) = d.checkpoint() { die(e) }
        }
        "learn" => {
            let mut round = 0;
            if let Some(mut n) = sleep::Night::begin(d.dir(), &d.mem) {
                n.go(|s| { if s.round != round { round = s.round; eprintln!("круг {round} из {}", s.rounds) } false });
                n.end().unwrap_or_else(|e| die(e));
            }
            match Sense::load(&d.dir().join(sense::FILE)).unwrap_or_else(|e| die(e)) {
                Some(s) => println!("чутьё училось на текстах: {}, знает слов и частей: {} ({:?})", s.learned.len(), s.len(), t.elapsed()),
                None => die("учиться не на чем: нужен связный текст"),
            }
        }
        "pattern" => say(&terminal::pattern(&d.mem, &Frames::of(d.dir(), &d.mem).unwrap_or_else(|e| die(e)), rest)),
        "state" => say(&terminal::state(&d.mem, "служба не работает", sleep::fatigue(d.dir(), &d.mem), sleep::plugged(), &Times::new(d.dir()).all().unwrap_or_else(|e| die(e)))),
        "path" | "weigh" => {
            let s = if cmd == "weigh" { Sense::load(&d.dir().join(sense::FILE)).unwrap_or_else(|e| die(e)) } else { None };
            if let Some(t) = terminal::toward(&d.mem, s.as_ref(), cmd, rest) { say(&t) }
        }
        _ => if let Some(t) = terminal::answer(&d.mem, cmd, rest) { say(&t) },
    }
}

/// Служба работает: спросить её.
fn remote(s: &serve::Client, cmd: &str, rest: &[String]) {
    let ask = |path: &str, body: &[u8]| match s.ask(path, body) {
        Ok((200, b)) => Ok(String::from_utf8_lossy(&b).into_owned()),
        Ok((_, b)) => Err(String::from_utf8_lossy(&b).into_owned()),
        Err(e) => Err(format!("служба не ответила: {e}")),
    };
    match cmd {
        "read" => {
            let (k, files) = kind(rest);
            let mut bad = false;
            for f in files {
                let r = std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| ask(&format!("read?name={}{}", serve::wrap(name(f)), k.map_or(String::new(), |k| format!("&as={}", serve::wrap(k)))), &b));
                match r { Ok(t) => println!("{f}: {}", api::said(&t)), Err(e) => { eprintln!("{f}: {e}"); bad = true } }
            }
            if bad { std::process::exit(1) }
        }
        "stop" => { ask("stop", &[]).unwrap_or_else(|e| die(e)); println!("память сохранена, служба остановлена") }
        "learn" => { let r = ask("learn", &[]).unwrap_or_else(|e| die(e)); println!("чутьё выучилось: {r}") }
        "reread" => { ask("reread", &[]).unwrap_or_else(|e| die(e)); println!("память перечитала себя") }
        _ => say(&ask("terminal", [&[cmd.to_string()], rest].concat().join("\0").as_bytes()).unwrap_or_else(|e| die(e))),
    }
}

/// Описание для systemd: служба сама стартует при входе в систему.
fn unit(dir: &str, rest: &[String]) {
    let full = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|e| die(format!("{}: {e}", p.display()))).to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%");
    let me = std::env::current_exe().unwrap_or_else(|e| die(e));
    let port = rest.first().map_or(serve::PORT, |p| p.parse().unwrap_or_else(|_| die("порт это число")));
    print!("[Unit]\nDescription=Axiom memory\n\n[Service]\nExecStart=\"{}\" \"{}\" serve {port}\nExecStop=\"{0}\" \"{1}\" stop\nRestart=on-failure\nRestartSec=5\nTimeoutStopSec=120\n\n[Install]\nWantedBy=default.target\n", full(&me).replace('$', "$$"), full(dir.as_ref()).replace('$', "$$"));
}
