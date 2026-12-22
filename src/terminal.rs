//! Ответы для терминала. Паспорт:
//! кто: пишет ответы памяти словами, чтобы их читал человек;
//! принимает: память, команду и её слова;
//! отдаёт: текст или пусто, если такой команды нет;
//! зовёт: assemble, memory, store;
//! меняет: ничего;
//! не делает: не печатает сам: один и тот же текст отдают и программа, и служба;
//! при замене: свободно: другие модули от вида текста не зависят.

use crate::{memory::{Memory, Variant}, store::*};
use std::time::Instant;

macro_rules! say { ($o:expr, $($x:tt)*) => { { $o += &format!($($x)*); $o.push('\n'); } } }

fn top(m: &Memory, shelf: u8, n: usize) -> String {
    let mut use_ = std::collections::HashMap::new();
    for s in m.split.values() { for &p in s { *use_.entry(p).or_insert(0u32) += 1 } }
    let c = |i: Id| if shelf == PART { use_.get(&i).copied().unwrap_or(0) } else { m.count[i as usize] };
    let mut v: Vec<Id> = (0..m.store.len() as Id).filter(|&i| m.store.on(i, shelf) && (shelf != PART || i >= 256 && !m.store.on(i, SIGN))).collect();
    let k = v.len();
    v.sort_by_key(|&i| std::cmp::Reverse(c(i)));
    format!("{k}: {}", v.iter().take(n).map(|&i| format!("{}·{}", m.store.text(i).replace('\n', "⏎"), c(i))).collect::<Vec<_>>().join(" | "))
}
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
            say!(o, "двойники {}\nпамять {} КБ, файл {} КБ", tw.join(" "), m.ram() / 1024, m.save().len() / 1024);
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
        "new" => {
            let u = m.read(a.join(" ").as_bytes());
            for (u, s) in u.iter().zip(m.surprise(&u)) { if !u.edge { o += &format!("{}[{s:.0}{}] ", crate::show(&u.bytes), if u.id.is_none() { "*" } else { "" }) } }
            o.push('\n');
        }
        _ => return None,
    }
    Some(o)
}
