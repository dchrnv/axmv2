//! Учится ли большая память новому: `learning <прошлое…> <новая книга>`.
//! Сравнивает разбор слов новой книги в пустой памяти и после прошлого.
use axmv2::{store::*, Memory};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (new, past) = a.split_last().expect("нужны файлы");
    let book = std::fs::read(new).unwrap();
    let mut alone = Memory::new();
    alone.ingest("книга", &book).unwrap();
    let mut m = Memory::new();
    for f in past { m.ingest(f, &std::fs::read(f).unwrap()).unwrap(); }
    let t = std::time::Instant::now();
    let r = m.ingest("книга", &book).unwrap();
    let text = |m: &Memory, id: Id| m.split_of(id).unwrap().iter().map(|&p| m.store.text(p)).collect::<Vec<_>>();
    let (mut n, mut same, mut kin_a, mut kin_m) = (0, 0, 0, 0);
    let mut used = std::collections::HashSet::new();
    let mut show = vec![];
    for (w, s) in alone.splits() {
        let u = m.read(&alone.store.bytes(w));
        let [axmv2::memory::Unit { id: Some(id), .. }] = &u[..] else { continue };
        if m.split_of(*id).is_none() { continue }
        n += 1;
        used.extend(m.split_of(*id).unwrap().iter().copied().filter(|&p| !m.store.on(p, SIGN)));
        kin_a += !alone.kin(w).is_empty() as u32;
        kin_m += !m.kin(*id).is_empty() as u32;
        let (x, y) = (s.iter().map(|&p| alone.store.text(p)).collect::<Vec<_>>(), text(&m, *id));
        if x == y { same += 1 } else if alone.count[w as usize] > 60 { show.push(format!("{} → {}", x.join("·"), y.join("·"))) }
    }
    println!("прошлое {} МБ, чтение книги {:.2?}", m.pieces.iter().map(|p| p.bytes as usize).sum::<usize>() / 1_000_000, t.elapsed());
    println!("родилось частей {}, в разборе её слов стоит {} разных частей (в пустой памяти {})", r.born[1], used.len(), alone.splits().flat_map(|x| x.1).filter(|&&p| !alone.store.on(p, SIGN)).collect::<std::collections::HashSet<_>>().len());
    println!("слов {n}, разобраны так же {:.0} %, с родней: в пустой памяти {kin_a}, после прошлого {kin_m}", same as f64 * 100.0 / n as f64);
    show.sort();
    println!("{}", show.iter().step_by(show.len() / 25 + 1).cloned().collect::<Vec<_>>().join(" | "));
}
