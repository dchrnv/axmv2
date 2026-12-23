//! Окно наружу. Паспорт:
//! кто: переводит вопросы программ в вызовы памяти, а ответы в JSON;
//! принимает: имя команды и байты;
//! отдаёт: JSON; для `save` байты снимка;
//! зовёт: assemble, focus, frames, kinds, memory, passport, sense, sleep, splice, store, times;
//! меняет: память (`read`, `load`, `reread`, `reset`);
//! не делает: сам ничего не решает и не ищет;
//! при замене: имена команд и полей JSON держит страница: менять их вместе с `page/`.

use crate::{kinds, memory::*, show, store::*};
use std::collections::HashMap;
use std::fmt::Write;

fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), '\n' => o.push_str("\\n"), '\t' => o.push_str("\\t"),
            c if (c as u32) < 32 => { let _ = write!(o, "\\u{:04x}", c as u32); }
            c => o.push(c),
        }
    }
    o + "\""
}
fn list<T>(it: impl IntoIterator<Item = T>, f: impl Fn(T) -> String) -> String { format!("[{}]", it.into_iter().map(f).collect::<Vec<_>>().join(",")) }

fn kind(m: &Memory, id: Id) -> &'static str {
    if id < 256 && m.store.shelf[id as usize] & (SIGN | GAP) == 0 { "byte" } else if m.store.on(id, PHRASE) { "phrase" }
    else if m.store.on(id, WORD) { "word" } else if m.store.on(id, SIGN) { "sign" } else if m.store.on(id, PART) { "part" } else if m.store.on(id, GAP) { "gap" } else { "byte" }
}
fn node(m: &Memory, id: Id, n: u32) -> String { format!("{{\"id\":{id},\"t\":{},\"n\":{n},\"k\":\"{}\"}}", q(&m.store.text(id)), kind(m, id)) }

fn place(m: &Memory, p: &Place) -> String {
    let b = &m.pieces[p.piece];
    let hit = p.at + 1;
    format!("{{\"piece\":{},\"pct\":{:.1},\"a\":{},\"hit\":{},\"b\":{}}}", q(&b.name), (p.at - b.start) as f64 * 100.0 / (b.end - b.start).max(1) as f64,
        q(&m.text(p.from, p.at)), q(&m.text(p.at, hit)), q(&m.text(hit, p.to)))
}

pub fn thing(m: &Memory, id: Id) -> String {
    if id as usize >= m.store.len() { return "{}".into() }
    let k = kind(m, id);
    let s = &m.store;
    let uses = |i: Id| m.uses.get(i as usize).copied().unwrap_or(0);
    let mut roles = vec![];
    for (b, n) in [(PHRASE, "phrase"), (WORD, "word"), (PART, "part"), (SIGN, "sign")] { if s.on(id, b) { roles.push(n) } }
    let split: &[Id] = m.split_of(id).unwrap_or(&[]);
    let body = s.body(id);
    // Вверх: слова, где эта часть стоит в разборе, и связки, где стоит слово.
    let mut words: Vec<Id> = m.splits().filter(|(_, v)| v.contains(&id)).map(|x| x.0).filter(|&w| w != id).collect();
    words.sort_by_key(|&w| (std::cmp::Reverse(m.count[w as usize]), w));
    let nw = words.len();
    let mut phrases: Vec<Id> = s.up(id).filter(|&p| s.on(p, PHRASE)).collect();
    phrases.sort_by_key(|&w| (std::cmp::Reverse(m.count[w as usize]), w));
    let np = phrases.len();
    let at = m.at_any(id, 20_000);
    let edge = |f: &dyn Fn(usize) -> Option<Id>| {
        let mut c: HashMap<Id, u32> = HashMap::new();
        for &p in &at { if let Some(x) = f(p as usize) { *c.entry(x).or_default() += 1 } }
        let mut v: Vec<_> = c.into_iter().collect();
        v.sort_by_key(|x| (std::cmp::Reverse(x.1), x.0));
        v.truncate(8);
        v
    };
    let len = if k == "phrase" { body.len() } else { 1 };
    let next = edge(&|p| m.next_word(p + len - 1));
    let prev = edge(&|p| m.prev_word(p));
    let near = m.near(&[(id, 1.0)], 12);
    let inst = if k == "word" || k == "sign" { m.instead(id, 10) } else { vec![] };
    let step = (at.len() / 5).max(1);
    let places: Vec<Place> = at.iter().rev().step_by(step).take(5).map(|&p| { let (from, to) = m.quote(p); Place { piece: m.piece_at(p), at: p, from, to, score: 0.0 } }).collect();
    let fam = m.kin(id);
    let bytes = s.bytes(id);
    let cnt = |i: Id| node(m, i, m.count[i as usize]);
    format!("{{\"id\":{id},\"hint\":{},\"t\":{},\"k\":\"{k}\",\"roles\":{},\"n\":{},\"total\":{},\"size\":{},\"items\":{},\"split\":{},\"signs\":{},\"bytes\":{},\"words\":{},\"nw\":{nw},\"phrases\":{},\"np\":{np},\"next\":{},\"prev\":{},\"near\":{},\"instead\":{},\"twin\":{},\"kin\":{},\"places\":{}}}",
        s.on(id, HINT), q(&show(&bytes)), list(&roles, |r| q(r)), if k == "part" { uses(id) } else { m.count[id as usize] }, at.len(), s.size(id),
        list(if k == "phrase" { body } else { &[] }, |&i| cnt(i)),
        list(split, |&i| node(m, i, uses(i))),
        list(if k == "phrase" { vec![] } else { m.signs_of(id) }.iter().take(60), |&i| node(m, i, m.count[i as usize])),
        list(bytes.iter().take(64), |b| b.to_string()),
        list(words.iter().take(14), |&i| cnt(i)), list(phrases.iter().take(14), |&i| cnt(i)),
        list(next, |x| node(m, x.0, x.1)), list(prev, |x| node(m, x.0, x.1)),
        list(near, |x| node(m, x.0, x.2)), list(inst, |x| node(m, x.0, x.1)),
        list(m.twin.get(&id).into_iter().flatten(), |&i| cnt(i)), list(fam.iter().take(14), |&i| cnt(i)), list(&places, |p| place(m, p)))
}

pub fn shelves(m: &Memory) -> String {
    let uses = |i: Id| m.uses.get(i as usize).copied().unwrap_or(0);
    let tops = |b: u8, f: &dyn Fn(Id) -> bool, c: &dyn Fn(Id) -> u32| {
        let mut v: Vec<Id> = (0..m.store.len() as Id).filter(|&i| m.store.on(i, b) && f(i)).collect();
        let n = v.len();
        v.sort_by_key(|&i| (std::cmp::Reverse(c(i)), i));
        format!("{{\"n\":{n},\"top\":{}}}", list(v.iter().take(40), |&i| node(m, i, c(i))))
    };
    let cnt = |i: Id| m.count[i as usize];
    let long = |i: Id| i >= 256 && m.signs_of(i).len() > 1;
    let mut sg: HashMap<Id, u32> = HashMap::new();
    for (id, &c) in m.count.iter().enumerate() {
        let id = id as Id;
        if c == 0 || m.store.on(id, PHRASE) { continue }
        for s in m.signs_of(id) { *sg.entry(s).or_default() += c }
    }
    let signs = tops(SIGN, &|_| true, &|i| sg.get(&i).copied().unwrap_or(0));
    let parts = tops(PART, &|i| long(i) && uses(i) > 0, &uses);
    let words = tops(WORD, &|i| cnt(i) > 0 && (long(i) || m.signs_of(i).len() == 1), &cnt);
    let phrases = tops(PHRASE, &|_| true, &cnt);
    let mut tw: Vec<(Id, Id)> = m.twin.iter().flat_map(|(&a, v)| v.iter().map(move |&b| (a, b))).filter(|x| x.0 < x.1).collect();
    tw.sort();
    format!("{{\"signs\":{signs},\"parts\":{parts},\"words\":{words},\"phrases\":{phrases},\"twins\":{},\"edges\":{},\"pieces\":{},\"things\":{},\"row\":{},\"ram\":{},\"text\":{}}}",
        list(tw, |(a, b)| format!("[{},{}]", node(m, a, 0), node(m, b, 0))),
        list(&m.rules, |r| list(&r.edges, |&e| q(&m.store.text(e)))),
        list(&m.pieces, |p| format!("{{\"name\":{},\"bytes\":{},\"seen\":{},\"born\":{},\"kind\":{}}}", q(&p.name), p.bytes, p.seen, p.born, q(kinds::title(m.rules[p.rule as usize].kind)))),
        m.store.len(), m.words, m.laid(), m.pieces.iter().map(|p| p.bytes as u64).sum::<u64>())
}

/// Вещь названа номером или самим словом.
fn which(m: &Memory, t: &str) -> Option<Id> {
    match t.parse::<Id>() { Ok(i) => Some(i).filter(|&i| (i as usize) < m.store.len()), Err(_) => m.read(t.as_bytes()).iter().find(|u| !u.edge).and_then(|u| u.id) }
}
pub fn text(t: &str) -> String { q(t) }
pub fn error(t: &str) -> String { format!("{{\"error\":{}}}", q(t)) }
pub fn report(r: &Report) -> String { format!("{{\"again\":{},\"born\":{:?},\"bytes\":{}}}", r.again, r.born, r.bytes) }
/// Отчёт о приёме словами: для терминала, который спрашивает службу.
pub fn said(r: &str) -> String {
    if r.contains("\"again\":true") { return "уже знаю, ничего не родилось".into() }
    let n: Vec<&str> = r.split_once("\"born\":[").and_then(|x| x.1.split_once(']')).map_or(vec![], |x| x.0.split(", ").collect());
    match n[..] { [s, p, w, f] => format!("знаков {s}, частей {p}, слов {w}, связок {f}"), _ => r.into() }
}
/// Кто отвечает: версия и размер памяти.
pub fn about(m: &Memory, dir: &str) -> String {
    format!("{{\"name\":\"axmv2\",\"version\":{},\"dir\":{},\"pieces\":{},\"things\":{},\"size\":{},\"held\":{}}}", q(env!("CARGO_PKG_VERSION")), q(dir), m.pieces.len(), m.store.len(), m.laid(), m.ram())
}

/// Вопросы: память не меняется, спрашивать могут многие сразу. Пусто, если
/// такого вопроса нет.
pub fn look(m: &Memory, cmd: &str, arg: &[u8]) -> Option<Vec<u8>> {
    let txt = String::from_utf8_lossy(arg);
    Some(match cmd {
        "kind" => q(kinds::title(kinds::detect(arg))),
        "ask" => {
            let (terms, places, near) = m.ask(&txt, 6);
            format!("{{\"terms\":{},\"places\":{},\"near\":{}}}",
                list(&terms, |t| format!("{{\"q\":{},\"seen\":{},\"forms\":{}}}", q(&t.0), t.1.iter().any(|f| f.1 == 1.0), list(t.1.iter().take(16), |f| node(m, f.0, m.count[f.0 as usize])))),
                list(&places, |p| place(m, p)), list(&near, |x| node(m, x.0, x.2)))
        }
        "thing" => which(m, &txt).map_or("{}".into(), |i| thing(m, i)),
        "made" => {
            // Пусто: собрать всё, что ожидается сильнее прочего; иначе вокруг слова.
            let one = |v: &Variant| { let t = |b: &[u8]| q(&show(b)); format!("{{\"t\":{},\"head\":{},\"tail\":{},\"like\":{},\"sure\":{}}}", t(&v.bytes), t(&v.head), t(&v.tail), t(&v.like), v.score >= crate::assemble::SURE) };
            match which(m, &txt) {
                Some(id) => format!("{{\"words\":{},\"after\":{}}}", list(&m.variants_of(id, 16), one), list(m.could_follow(id, 12), |x| node(m, x.0, 0))),
                None if !txt.is_empty() => "{\"words\":[],\"after\":[]}".into(),
                None => {
                    let mut all = vec![];
                    let mut tried: Vec<&[Id]> = vec![];
                    for (i, r) in m.rules.iter().enumerate().rev() {
                        if !kinds::akin(r.kind, kinds::SELF) || tried.contains(&&r.edges[..1.min(r.edges.len())]) { continue }
                        tried.push(&r.edges[..1.min(r.edges.len())]);
                        all.extend(m.variants(i, None, 60));
                    }
                    all.sort_by(|a, b| b.score.total_cmp(&a.score));
                    all.truncate(60);
                    format!("{{\"words\":{}}}", list(&all, one))
                }
            }
        }
        "phrases" => match which(m, &txt) {
            Some(id) => list(m.phrases(id, 12), |s| {
                let [l, j, r] = m.spliced_text(&s);
                let of = |p: u32| q(&m.pieces[m.piece_at(p)].name);
                format!("{{\"left\":{},\"joint\":{},\"right\":{},\"a\":{},\"b\":{},\"sure\":{}}}", q(&l), q(&j), q(&r), of(s.left.0), of(s.right.0), s.score >= crate::splice::SURE)
            }),
            None => "[]".into(),
        },
        "could" => match m.would_make(arg).filter(|v| v.score >= crate::assemble::WEAK) {
            Some(v) => format!("{{\"head\":{},\"tail\":{},\"like\":{},\"sure\":{}}}", q(&show(&v.head)), q(&show(&v.tail)), q(&show(&v.like)), v.score >= crate::assemble::SURE),
            None => "{}".into(),
        },
        "new" => {
            let u = m.read(arg);
            let s = m.surprise(&u);
            list(u.iter().zip(s), |(u, s)| format!("{{\"t\":{},\"id\":{},\"e\":{},\"b\":{s:.1}}}", q(&show(&u.bytes)), u.id.map_or(-1, |i| i as i64), u.edge))
        }
        "passports" => {
            let all = crate::passport::all();
            list(&all, |p| format!("{{\"m\":{},\"t\":{},\"f\":{},\"by\":{},\"notes\":{}}}", q(p.module), q(p.title), list(&p.fields, |f| format!("[{},{}]", q(f.0), q(f.1))), list(crate::passport::called_by(p.module, &all), q), q(&p.notes)))
        }
        "shelves" => shelves(m),
        "save" => return Some(m.save()),
        _ => return None,
    }.into_bytes())
}

/// Пути от начала к цели.
#[cfg(not(target_arch = "wasm32"))]
pub fn path(m: &Memory, from: &str, goal: &str) -> String {
    let paths = crate::focus::Focus::new(m, None, goal).map_or(vec![], |f| f.paths(from));
    format!("{{\"paths\":{}}}", list(&paths, |p| format!("{{\"reach\":{:.2},\"parts\":{}}}", p.reach,
        list(&p.parts, |&(a, b)| { let k = &m.pieces[m.piece_at(a)]; format!("{{\"piece\":{},\"pct\":{:.1},\"t\":{}}}", q(&k.name), (a - k.start) as f64 * 100.0 / (k.end - k.start).max(1) as f64, q(&m.text(a, b + 1))) }))))
}
/// Какой вариант ближе к цели. Порядок вариантов сохраняется.
#[cfg(not(target_arch = "wasm32"))]
pub fn weigh(m: &Memory, sense: Option<&crate::sense::Sense>, goal: &str, variants: &[&str]) -> String {
    let v = crate::focus::Focus::new(m, sense, goal).map(|f| f.weigh(variants));
    format!("{{\"sense\":{},\"stale\":{},\"variants\":{}}}", sense.is_some(), sense.is_none_or(|s| s.fatigue(m) > 0), list(v.into_iter().flatten().zip(variants), |((s, a), t)| format!("{{\"t\":{},\"score\":{s:.2},\"ahead\":{a:.3}}}", q(t))))
}

/// Узоры: строения, замены слова или такой же узор, что во фразе.
#[cfg(not(target_arch = "wasm32"))]
pub fn pattern(m: &Memory, f: &crate::frames::Frames, text: &str) -> String {
    let seen = |s: &crate::frames::Seen| { let [a, b] = s.text(m); format!("{{\"piece\":{},\"kind\":{},\"a\":{},\"b\":{}}}", q(&m.pieces[s.piece].name), q(s.kind(m)), q(&a), q(&b)) };
    let words: Vec<_> = m.read(text.as_bytes()).into_iter().filter(|u| !u.edge).collect();
    match &words[..] {
        [] => { let v = f.forms(m); format!("{{\"seen\":{},\"forms\":{}}}", f.len(), list(&v, |(t, n, p)| format!("{{\"form\":{},\"n\":{n},\"pieces\":{}}}", q(t), p.len()))) }
        [w] => format!("{{\"swaps\":{}}}", list(w.id.map_or(vec![], |i| f.swaps(m, i)).iter().take(40), |(w, s)| format!("{{\"t\":{},\"n\":{},\"places\":{}}}", q(&m.store.text(*w)), s.len(), list(s.iter().take(3), &seen)))),
        _ => match f.like(m, text) { None => "{}".into(), Some((p, _, v)) => format!("{{\"form\":{},\"places\":{}}}", q(&p.form()), list(&v, &seen)) },
    }
}
/// Что с памятью сейчас: на ногах, дремлет или учится, насколько устала, что было недавно.
#[cfg(not(target_arch = "wasm32"))]
pub fn state(now: &str, round: usize, rounds: usize, fatigue: u64, plugged: bool, times: &[crate::times::Moment]) -> String {
    format!("{{\"now\":{},\"round\":{round},\"rounds\":{rounds},\"fatigue\":{fatigue},\"sleeps\":{{\"plugged\":{},\"battery\":{}}},\"plugged\":{plugged},\"times\":{}}}", q(now), crate::sleep::TIRED, crate::sleep::WORN,
        list(times.iter().rev().take(20), |t| format!("{{\"when\":{},\"zone\":{},\"at\":{},\"what\":{},\"much\":{}}}", t.when, t.zone, q(&t.text()), q(&t.what.map_or("?".into(), |w| format!("{w:?}").to_lowercase())), t.much)))
}

pub fn call(m: &mut Memory, cmd: &str, arg: &[u8]) -> Vec<u8> {
    let err = |e: Error| error(&e.to_string());
    match cmd {
        c if c == "read" || c.starts_with("read:") => {
            let kind = c.strip_prefix("read:").and_then(kinds::by_name);
            let k = arg.iter().position(|&b| b == 0).unwrap_or(0);
            match m.ingest_as(&String::from_utf8_lossy(&arg[..k]), &arg[(k + 1).min(arg.len())..], kind) {
                Ok(r) => report(&r),
                Err(e) => err(e),
            }
        }
        "load" => match Memory::load(arg) { Ok(n) => { *m = n; "{}".into() } Err(e) => err(e) },
        "reread" => match m.reread() { Ok(n) => { *m = n; "{}".into() } Err(e) => err(e) },
        "reset" => { *m = Memory::new(); "{}".into() }
        _ => return look(m, cmd, arg).unwrap_or_else(|| error("нет такой команды").into_bytes()),
    }.into_bytes()
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;
    static mut MEM: Option<Memory> = None;
    static mut OUT: Vec<u8> = Vec::new();
    #[no_mangle] pub extern "C" fn room(n: usize) -> *mut u8 { let mut v = vec![0u8; n.max(1)].into_boxed_slice(); let p = v.as_mut_ptr(); std::mem::forget(v); p }
    /// Вход: «команда», ноль, байты. Вход освобождается здесь же.
    #[no_mangle] #[allow(static_mut_refs)] pub unsafe extern "C" fn run(p: *mut u8, n: usize) -> *const u8 {
        let v = Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, n.max(1)));
        let k = v.iter().position(|&b| b == 0).unwrap_or(n);
        let cmd = String::from_utf8_lossy(&v[..k]).into_owned();
        OUT = call(MEM.get_or_insert_with(Memory::new), &cmd, &v[(k + 1).min(n)..n]);
        OUT.as_ptr()
    }
    #[no_mangle] #[allow(static_mut_refs)] pub unsafe extern "C" fn size() -> usize { OUT.len() }
}
