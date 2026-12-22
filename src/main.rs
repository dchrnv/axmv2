//! Команды. Паспорт:
//! кто: программа для терминала;
//! принимает: папку памяти, команду и её слова;
//! отдаёт: текст на экран;
//! зовёт: assemble, disk, kinds, memory, passport, store;
//! меняет: файлы в папке памяти (`read`, `reread`);
//! не делает: не решает, как резать и искать: только зовёт память и печатает;
//! при замене: свободно: на память и другие модули не влияет.
use axmv2::{disk::Disk, store::*, Memory};
use std::time::Instant;
fn top(m: &Memory, shelf: u8, n: usize) -> String {
    let mut use_ = std::collections::HashMap::new();
    for s in m.split.values() { for &p in s { *use_.entry(p).or_insert(0u32) += 1 } }
    let c = |i: Id| if shelf == PART { use_.get(&i).copied().unwrap_or(0) } else { m.count[i as usize] };
    let mut v: Vec<Id> = (0..m.store.len() as Id).filter(|&i| m.store.on(i, shelf) && (shelf != PART || i >= 256 && !m.store.on(i, SIGN))).collect();
    let k = v.len();
    v.sort_by_key(|&i| std::cmp::Reverse(c(i)));
    format!("{k}: {}", v.iter().take(n).map(|&i| format!("{}·{}", m.store.text(i).replace('\n', "⏎"), c(i))).collect::<Vec<_>>().join(" | "))
}
fn main() {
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
        _ => {}
    }
    if a.len() < 2 { eprintln!("axmv2 <папка> read [--as self|games|dense|json|words] <файлы…> | ask <вопрос> | shelves | make [слово] | reread | new <текст>\naxmv2 guide | passport [модуль]"); return }
    let t = Instant::now();
    let mut d = Disk::open(&a[0]).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(1) });
    eprintln!("открыто за {:?}, досчитано из журнала кусков: {}", t.elapsed(), d.replayed);
    match a[1].as_str() {
        "read" => {
            let (kind, files) = match &a[2..] {
                [k, name, rest @ ..] if k == "--as" => match axmv2::kinds::by_name(name) {
                    Some(k) => (Some(k), rest),
                    None => { eprintln!("не знаю такого типа: {name}"); return }
                },
                rest => (None, rest),
            };
            for f in files {
                let b = match std::fs::read(f) { Ok(b) => b, Err(e) => { eprintln!("{f}: {e}"); continue } };
                let t = Instant::now();
                match d.ingest(f.rsplit('/').next().unwrap(), &b, kind) {
                    Ok(r) if r.again => println!("{f}: уже знаю, ничего не родилось ({:?})", t.elapsed()),
                    Ok(r) => println!("{f} ({}): знаков {}, частей {}, слов {}, связок {} ({:?})", axmv2::kinds::title(d.mem.rules[d.mem.pieces[r.piece].rule as usize].kind), r.born[0], r.born[1], r.born[2], r.born[3], t.elapsed()),
                    Err(e) => eprintln!("{f}: {e}"),
                }
            }
            if let Err(e) = d.checkpoint() { eprintln!("{e}") }
        }
        "reread" => {
            let t = Instant::now();
            match d.mem.reread() {
                Ok(m) => { d.mem = m; println!("перечитано кусков: {} ({:?})", d.mem.pieces.len(), t.elapsed()) }
                Err(e) => { eprintln!("{e}"); return }
            }
            if let Err(e) = d.checkpoint() { eprintln!("{e}") }
        }
        "make" => {
            let m = &d.mem;
            let show = |v: &axmv2::memory::Variant| println!("{}  ({}+{}, как {})", axmv2::show(&v.bytes), axmv2::show(&v.head), axmv2::show(&v.tail), axmv2::show(&v.like));
            if let Some(w) = a.get(2) {
                match m.read(w.as_bytes()).iter().find_map(|u| u.id) {
                    Some(id) => {
                        m.variants_of(id, 20).iter().for_each(show);
                        println!("после него могло бы стоять: {}", m.could_follow(id, 15).iter().map(|x| m.store.text(x.0)).collect::<Vec<_>>().join(", "));
                        for s in m.phrases(id, 12) { let [l, j, r] = m.spliced_text(&s).map(|t| t.replace(['\n', '\r', '\u{c}'], " ")); println!("— {l}[{j}]{r}") }
                    }
                    None => match m.would_make(w.as_bytes()).filter(|v| v.score >= axmv2::assemble::WEAK) { Some(v) => { println!("не встречалось, но складывается:"); show(&v) } None => println!("не встречалось и не складывается") },
                }
            } else { for i in 0..m.rules.len() { m.variants(i, None, 30).iter().for_each(show) } }
        }
        "shelves" => {
            let m = &d.mem;
            for r in &m.rules { println!("границы: {:?}", r.edges.iter().map(|&e| m.store.text(e)).collect::<String>()) }
            for (n, s) in [("знаки", SIGN), ("части", PART), ("слова", WORD), ("связки", PHRASE)] { println!("{n} {}\n", top(m, s, 60)) }
            let mut tw: Vec<_> = m.twin.iter().map(|(&a, b)| m.store.text(a) + "→" + &b.iter().map(|&b| m.store.text(b)).collect::<String>()).collect();
            tw.sort();
            println!("двойники {}\nпамять {} КБ, файл {} КБ", tw.join(" "), m.ram() / 1024, m.save().len() / 1024);
        }
        "ask" => {
            let q = a[2..].join(" ");
            let t = Instant::now();
            let (terms, places, near) = d.mem.ask(&q, 5);
            let dt = t.elapsed();
            let m = &d.mem;
            for (w, f) in &terms { println!("{w}: {}", f.iter().take(12).map(|x| m.store.text(x.0)).collect::<Vec<_>>().join(", ")) }
            println!("рядом: {}", near.iter().map(|x| format!("{}·{}", m.store.text(x.0), x.2)).collect::<Vec<_>>().join(", "));
            if let Some(f) = terms.first().and_then(|t| t.1.first()) { println!("на том же месте: {}", m.instead(f.0, 10).iter().map(|x| m.store.text(x.0)).collect::<Vec<_>>().join(", ")) }
            for p in places { println!("— [{} {}%] {}", m.pieces[p.piece].name, (p.at - m.pieces[p.piece].start) as u64 * 100 / (m.pieces[p.piece].end - m.pieces[p.piece].start) as u64, m.text(p.from, p.to)) }
            println!("{dt:?}");
        }
        "new" => {
            let u = d.mem.read(a[2..].join(" ").as_bytes());
            for (u, s) in u.iter().zip(d.mem.surprise(&u)) { if !u.edge { print!("{}[{s:.0}{}] ", axmv2::show(&u.bytes), if u.id.is_none() { "*" } else { "" }) } }
            println!();
        }
        _ => eprintln!("не знаю такой команды"),
    }
}
