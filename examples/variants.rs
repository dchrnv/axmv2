//! Проверка сборки вариантов: `variants <книга> [другие тексты…]`.
//! Последняя пятая часть книги прячется, слова собираются по первым четырём.
use axmv2::{assemble::*, memory::Memory, store::*};
use std::collections::{HashMap, HashSet};
fn words(b: &[u8]) -> Vec<Vec<char>> {
    String::from_utf8_lossy(b).split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).map(|w| w.chars().collect()).collect()
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let b = std::fs::read(&a[0]).unwrap();
    let mut c = b.len() * 4 / 5;
    while b[c] & 0xc0 == 0x80 { c += 1 }
    let mut m = Memory::new();
    m.ingest("начало", &b[..c]).unwrap();
    let seen: HashSet<String> = (256..m.store.len() as Id).filter(|&i| m.store.on(i, WORD)).map(|i| m.store.text(i)).collect();
    let hidden: HashSet<String> = words(&b[c..]).into_iter().map(|w| w.into_iter().collect::<String>()).filter(|w| !seen.contains(w)).collect();
    let mut real = hidden.clone();
    for f in &a[1..] { real.extend(words(&std::fs::read(f).unwrap()).into_iter().map(|w| w.into_iter().collect::<String>())) }
    // Половины слова: все разрезы.
    let mut ids: HashMap<Vec<char>, u32> = HashMap::new();
    let mut text: Vec<String> = vec![];
    let mut id = |x: &[char], text: &mut Vec<String>| *ids.entry(x.to_vec()).or_insert_with(|| { text.push(x.iter().collect()); text.len() as u32 - 1 });
    let mut pairs = vec![];
    let mut sorted: Vec<&String> = seen.iter().collect();
    sorted.sort();
    for w in sorted {
        let w: Vec<char> = w.chars().collect();
        if !w.iter().all(|c| c.is_alphabetic()) { continue }
        for k in HEAD..=w.len() { if w.len() - k <= TAIL { pairs.push((id(&w[..k], &mut text), id(&w[k..], &mut text))) } }
    }
    let t = std::time::Instant::now();
    let h = holes(&pairs, &WORDS, None);
    let dt = t.elapsed();
    let mut made: Vec<(String, String)> = vec![];
    // Одно слово собирается несколькими разрезами; согласие разрезов считается.
    let mut had: HashMap<String, usize> = HashMap::new();
    let mut votes: Vec<(f32, f32)> = vec![];
    for x in &h {
        let w = text[x.head as usize].clone() + &text[x.tail as usize];
        if seen.contains(&w) { continue }
        if let Some(&i) = had.get(&w) { votes[i].1 += 1.0; continue }
        had.insert(w.clone(), made.len());
        votes.push((x.score, 1.0));
        made.push((w, format!("{}+{} (как {})", text[x.head as usize], text[x.tail as usize], text[x.because as usize])));
    }
    let mut order: Vec<usize> = (0..made.len()).collect();
    order.sort_by(|&a, &b| (votes[b].0 + AGREE * votes[b].1.ln()).total_cmp(&(votes[a].0 + AGREE * votes[a].1.ln())).then(a.cmp(&b)));
    let score: Vec<f32> = order.iter().map(|&i| votes[i].0 + AGREE * votes[i].1.ln()).collect();
    let made: Vec<(String, String)> = order.iter().map(|&i| made[i].clone()).collect();
    if let Ok(f) = std::env::var("OUT") { std::fs::write(f, made.iter().zip(&score).map(|(x, s)| format!("{}\t{}\t{s:.2}", x.0, x.1)).collect::<Vec<_>>().join("\n")).unwrap() }
    println!("спрятано новых слов {}, собрано {} за {dt:.2?}", hidden.len(), made.len());
    for n in [300, 1000, 3000, 10000] {
        let k = made.iter().take(n);
        println!("  первые {n}: в спрятанном {:.1} %, в других текстах есть {:.1} %", 100.0 * k.clone().filter(|x| hidden.contains(&x.0)).count() as f64 / n as f64, 100.0 * k.filter(|x| real.contains(&x.0)).count() as f64 / n as f64);
    }
    // Контроль: те же половины с той же частотой, но наугад.
    let mut x = 88172645463325252u64;
    let mut rnd = |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x % n as u64) as usize };
    let good: Vec<&(u32, u32)> = pairs.iter().collect();
    let (mut n, mut hit, mut r) = (0, 0, 0);
    let mut blind = vec![];
    while n < 10000 {
        let w = text[good[rnd(good.len())].0 as usize].clone() + &text[good[rnd(good.len())].1 as usize];
        if seen.contains(&w) { continue }
        n += 1;
        blind.push(w.clone());
        hit += hidden.contains(&w) as u32;
        r += real.contains(&w) as u32;
    }
    println!("  наугад: в спрятанном {:.2} %, в других текстах {:.2} %", hit as f64 / 100.0, r as f64 / 100.0);
    if let Ok(f) = std::env::var("OUT") { std::fs::write(f + ".blind", blind.join("\n")).unwrap() }
    if std::env::var("SHOW").is_ok() { for w in made.iter().step_by(37).take(60) { print!("{}{} | ", if real.contains(&w.0) { "✓" } else { "" }, w.1) } println!() }
    println!("  из спрятанных новых слов собрано заранее {}", made.iter().filter(|x| hidden.contains(&x.0)).count());
    // Этажом выше: половинами служат соседние слова.
    let near = |m: &Memory| -> Vec<(Id, Id)> { (0..m.row.len()).filter(|&p| m.row[p] != NONE && m.is_word(m.row[p]) && m.row.get(p + 1).is_some_and(|&g| g != NONE && m.store.text(g) == " ")).filter_map(|p| m.next_word(p).map(|n| (m.row[p], n))).collect() };
    let known = near(&m);
    let have: HashSet<(Id, Id)> = known.iter().copied().collect();
    let mut rest = m.clone();
    rest.ingest("конец", &b[c..]).unwrap();
    for f in &a[1..] { rest.ingest(f, &std::fs::read(f).unwrap()).unwrap(); }
    let truth: HashSet<(Id, Id)> = near(&rest).into_iter().filter(|x| !have.contains(x)).collect();
    {
        let h = holes(&known, &LINKS, None);
        print!("пары слов: ");
        for n in [100, 300, 1000, 3000] { print!("{n}: {:.1} %  ", 100.0 * h.iter().take(n).filter(|x| truth.contains(&(x.head, x.tail))).count() as f64 / n as f64) }
        println!();
        println!("  {}", h.iter().step_by(17).take(24).map(|x| format!("{} {}{}", m.store.text(x.head), m.store.text(x.tail), if truth.contains(&(x.head, x.tail)) { " ✓" } else { "" })).collect::<Vec<_>>().join(", "));
    }
    let v: Vec<&(Id, Id)> = known.iter().collect();
    let (mut n, mut hit) = (0, 0);
    while n < 10000 { let x = (v[rnd(v.len())].0, v[rnd(v.len())].1); if have.contains(&x) { continue } n += 1; hit += truth.contains(&x) as u32 }
    println!("  наугад {:.2} %", hit as f64 / 100.0);
}
