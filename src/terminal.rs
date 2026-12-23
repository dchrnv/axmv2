//! Ответы для терминала. Паспорт:
//! кто: пишет ответы памяти словами, чтобы их читал человек;
//! принимает: память, команду и её слова;
//! отдаёт: текст или пусто, если такой команды нет;
//! зовёт: assemble, focus, frames, memory, recall, sense, sleep, store, times;
//! меняет: ничего;
//! не делает: не печатает сам: один и тот же текст отдают и программа, и служба;
//! при замене: свободно: другие модули от вида текста не зависят.

use crate::{memory::{Memory, Variant}, store::*};
use std::time::Instant;

macro_rules! say { ($o:expr, $($x:tt)*) => { { $o += &format!($($x)*); $o.push('\n'); } } }

fn top(m: &Memory, shelf: u8, n: usize) -> String {
    let c = |i: Id| if shelf == PART { m.uses[i as usize] } else { m.count[i as usize] };
    let mut v: Vec<Id> = (0..m.store.len() as Id).filter(|&i| m.store.on(i, shelf) && (shelf != PART || i >= 256 && !m.store.on(i, SIGN))).collect();
    let k = v.len();
    v.sort_by_key(|&i| std::cmp::Reverse(c(i)));
    format!("{k}: {}", v.iter().take(n).map(|&i| format!("{}·{}", m.store.text(i).replace('\n', "⏎"), c(i))).collect::<Vec<_>>().join(" | "))
}
/// Имя текста без расширения.
fn title(m: &Memory, piece: usize) -> &str { let n = m.pieces[piece].name.as_str(); n.strip_suffix(".txt").unwrap_or(n) }
/// `a`: слова после команды.
pub fn answer(m: &Memory, cmd: &str, a: &[String]) -> Option<String> {
    let mut o = String::new();
    match cmd {
        "make" => {
            let show = |v: &Variant| format!("{}  ({}+{}, как {})\n", crate::show(&v.bytes), crate::show(&v.head), crate::show(&v.tail), crate::show(&v.like));
            if let Some(w) = a.first() {
                match m.read(w.as_bytes()).iter().find_map(|u| u.id) {
                    Some(id) => {
                        o.extend(m.variants_of(id, 20).iter().map(show));
                        say!(o, "после него могло бы стоять: {}", m.could_follow(id, 15).iter().map(|x| m.store.text(x.0)).collect::<Vec<_>>().join(", "));
                        for s in m.phrases(id, 12) { let [l, j, r] = m.spliced_text(&s).map(|t| t.replace(['\n', '\r', '\u{c}'], " ")); say!(o, "— {l}[{j}]{r}") }
                    }
                    None => match m.would_make(w.as_bytes()).filter(|v| v.score >= crate::assemble::WEAK) { Some(v) => { say!(o, "не встречалось, но складывается:"); o += &show(&v) } None => say!(o, "не встречалось и не складывается") },
                }
            } else { for i in 0..m.rules.len() { o.extend(m.variants(i, None, 30).iter().map(show)) } }
        }
        "shelves" => {
            for r in &m.rules { say!(o, "границы: {:?}", r.edges.iter().map(|&e| m.store.text(e)).collect::<String>()) }
            for (n, s) in [("знаки", SIGN), ("части", PART), ("слова", WORD), ("связки", PHRASE)] { say!(o, "{n} {}\n", top(m, s, 60)) }
            let mut tw: Vec<_> = m.twin.iter().map(|(&a, b)| m.store.text(a) + "→" + &b.iter().map(|&b| m.store.text(b)).collect::<String>()).collect();
            tw.sort();
            say!(o, "двойники {}\nвсего {} КБ, из них не на диске {} КБ", tw.join(" "), m.laid() / 1024, m.ram() / 1024);
        }
        "ask" => {
            let q = a.join(" ");
            let t = Instant::now();
            let (terms, places, near) = m.ask(&q, 5);
            let dt = t.elapsed();
            for (w, f) in &terms { say!(o, "{w}: {}", f.iter().take(12).map(|x| m.store.text(x.0)).collect::<Vec<_>>().join(", ")) }
            say!(o, "рядом: {}", near.iter().map(|x| format!("{}·{}", m.store.text(x.0), x.2)).collect::<Vec<_>>().join(", "));
            if let Some(f) = terms.first().and_then(|t| t.1.first()) { say!(o, "на том же месте: {}", m.instead(f.0, 10).iter().map(|x| m.store.text(x.0)).collect::<Vec<_>>().join(", ")) }
            for p in places { say!(o, "— [{} {}%] {}", m.pieces[p.piece].name, (p.at - m.pieces[p.piece].start) as u64 * 100 / (m.pieces[p.piece].end - m.pieces[p.piece].start) as u64, m.text(p.from, p.to)) }
            say!(o, "{dt:?}");
        }
        "recall" => {
            let v = crate::recall::recall(m, &a.join(" "), 5);
            if v.is_empty() { say!(o, "в прочитанном об этом ничего не нашлось") }
            for (i, p) in v.iter().enumerate() { say!(o, "[{}] {}, {}% от начала\n{}\n", i + 1, title(m, p.piece), p.at(m), p.text(m)) }
        }
        "books" => for i in 0..m.pieces.len() { say!(o, "{}", title(m, i)) },
        "new" => {
            let u = m.read(a.join(" ").as_bytes());
            for (u, s) in u.iter().zip(m.surprise(&u)) { if !u.edge { o += &format!("{}[{s:.0}{}] ", crate::show(&u.bytes), if u.id.is_none() { "*" } else { "" }) } }
            o.push('\n');
        }
        _ => return None,
    }
    Some(o)
}

/// Узоры: без слов все строения, на одно слово его замены, на фразу такой же узор.
#[cfg(not(target_arch = "wasm32"))]
pub fn pattern(m: &Memory, f: &crate::frames::Frames, a: &[String]) -> String {
    let mut o = String::new();
    let text = a.join(" ");
    let name = |s: &crate::frames::Seen| m.pieces[s.piece].name.clone();
    let known: Vec<_> = m.read(text.as_bytes()).into_iter().filter(|u| !u.edge).collect();
    if known.is_empty() {
        let v = f.forms(m);
        say!(o, "узоров {}, разных строений {}\n= то же, ~ заменено, + вставлено, - пропущено\n", f.len(), v.len());
        for (t, n, p) in v.iter().take(20) { say!(o, "{t}  встреч {n}, текстов {}", p.len()) }
    } else if known.len() == 1 {
        let Some(id) = known[0].id else { return "такого слова память не встречала\n".into() };
        let v = f.swaps(m, id);
        if v.is_empty() { say!(o, "на месте этого слова замен не видела") }
        for (w, s) in v.iter().take(12) { let [x, y] = s[0].text(m); say!(o, "{}·{}\n    [{}] {x} | {y}", m.store.text(*w), s.len(), name(&s[0])) }
    } else {
        match f.like(m, &text) {
            None => say!(o, "узора с заменой во фразе не видно"),
            Some((p, _, v)) => { say!(o, "узор {}{}", p.form(), if v.is_empty() { ", в прочитанном такого нет" } else { "" }); for s in v.iter().take(12) { let [x, y] = s.text(m); say!(o, "    [{}] {x} | {y}", name(s)) } }
        }
    }
    o
}
/// Состояние: усталость и последние события хроники.
#[cfg(not(target_arch = "wasm32"))]
pub fn state(m: &Memory, now: &str, fatigue: u64, plugged: bool, times: &[crate::times::Moment]) -> String {
    use crate::{sleep, times::What::*};
    let mut o = String::new();
    say!(o, "{now}\nусталость {fatigue}: спит от {} в сети и от {} на батарее; сейчас {}", sleep::TIRED, sleep::WORN, if plugged { "в сети" } else { "на батарее" });
    for t in times.iter().rev().take(12) {
        let name = || m.pieces.iter().find(|p| p.hash == t.of).map_or("(неизвестно)", |p| p.name.as_str());
        say!(o, "{}  {}", t.text(), match t.what {
            Some(Read) => format!("прочитано {}: нового {}", name(), t.much),
            Some(Again) => format!("показано знакомое: {}", name()),
            Some(Slept) => format!("уснула, усталость {}", t.much),
            Some(Woken) => format!("разбудили, осталось кругов: {}", t.much),
            Some(Rested) => format!("выспалась, учёба заняла {} с", t.much),
            None => "событие новой версии".into(),
        })
    }
    o
}
/// Ответы, которым нужна цель: `path` и `weigh`.
#[cfg(not(target_arch = "wasm32"))]
pub fn toward(m: &Memory, sense: Option<&crate::sense::Sense>, cmd: &str, a: &[String]) -> Option<String> {
    use crate::focus::Focus;
    let mut o = String::new();
    match (cmd, a) {
        ("path", [from, goal]) => {
            let paths = Focus::new(m, None, goal).map_or(vec![], |f| f.paths(from));
            if paths.is_empty() { say!(o, "к цели ничего не ведёт") }
            for p in paths {
                say!(o, "\nблизость к цели {:.0}%", p.reach * 100.0);
                for (a, b) in p.parts { say!(o, "  → [{}] {}", m.pieces[m.piece_at(a)].name, m.text(a, b + 1).replace(['\n', '\r', '\u{c}'], " ")) }
            }
        }
        ("weigh", [goal, variants @ ..]) if !variants.is_empty() => {
            match sense { None => say!(o, "чутьё ещё не училось (команда learn), сужу по общим словам"), Some(s) if s.fatigue(m) > 0 => say!(o, "после последней учёбы прочитано новое: стоит повторить learn"), _ => {} }
            let v: Vec<&str> = variants.iter().map(|x| x.as_str()).collect();
            let Some(f) = Focus::new(m, sense, goal) else { return Some("о такой цели память ничего не знает\n".into()) };
            let mut r: Vec<_> = f.weigh(&v).into_iter().zip(v).collect();
            r.sort_by(|a, b| b.0.0.total_cmp(&a.0.0));
            for ((s, ahead), t) in r { say!(o, "{s:6.2}  ближе, чем {:.0}% случайных мест: {t}", ahead * 100.0) }
        }
        ("path", _) => say!(o, "нужны начало и цель: path \"огонь\" \"колода Таро\""),
        ("weigh", _) => say!(o, "нужны цель и варианты: weigh \"цель\" \"вариант\" \"вариант\""),
        _ => return None,
    }
    Some(o)
}
