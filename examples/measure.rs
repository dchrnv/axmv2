//! Замеры: запустить `cargo run --release --example measure <файл>`.
use axmv2::{store::*, Memory};
use std::time::Instant;
fn main() {
    let f = std::env::args().nth(1).expect("нужен файл");
    let b = std::fs::read(&f).unwrap();
    let t = Instant::now();
    let mut m = Memory::new();
    m.ingest("книга", &b).unwrap();
    println!("чтение {:?}", t.elapsed());
    assert_eq!(m.piece_bytes(&m.pieces[0]), b);
    let ws: Vec<Id> = (256..m.store.len() as Id).filter(|&i| m.store.on(i, WORD) && m.count[i as usize] > 0).collect();
    let ok = ws.iter().filter(|&&w| matches!(&m.read(&m.store.bytes(w))[..], [u] if u.id == Some(w))).count();
    println!("узнаёт свои слова: {ok} из {}", ws.len());
    let known: Vec<Id> = (256..m.store.len() as Id).filter(|&i| m.store.on(i, PHRASE)).collect();
    let ok = known.iter().filter(|&&p| m.known_at(m.store.body(p), 0) == Some(p)).count();
    println!("узнаёт свои связки: {ok} из {}", known.len());
    let qs: Vec<String> = ws.iter().step_by(ws.len() / 300 + 1).map(|&w| m.store.text(w)).collect();
    let mut ts: Vec<f64> = qs.iter().map(|q| { let t = Instant::now(); std::hint::black_box(m.ask(q, 5)); t.elapsed().as_secs_f64() * 1e3 }).collect();
    ts.sort_by(f64::total_cmp);
    println!("вопрос, мс: обычный {:.2}, худший {:.2} ({} вопросов)", ts[ts.len() / 2], ts[ts.len() - 1], ts.len());
    // Мера нового: память знает 4/5 книги, судит о последней пятой части.
    let mut c = b.len() * 4 / 5;
    while c < b.len() && b[c] & 0xc0 == 0x80 { c += 1 }
    let mut h = Memory::new();
    h.ingest("начало", &b[..c]).unwrap();
    let mean = |u: &[axmv2::memory::Unit]| { let s = h.surprise(u); s.iter().sum::<f64>() / u.iter().filter(|u| !u.edge).count() as f64 };
    let mut u = h.read(&b[c..]);
    let real = mean(&u);
    let ix: Vec<usize> = (0..u.len()).filter(|&i| !u[i].edge).collect();
    let mut x = 1u64;
    for k in (1..ix.len()).rev() { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); u.swap(ix[k], ix[(x >> 33) as usize % (k + 1)]) }
    println!("битов на слово: продолжение книги {real:.2}, те же слова вперемешку {:.2}", mean(&u));
    println!("вещей {}, память {} КБ, снимок {} КБ, исходник {} КБ", m.store.len(), m.ram() / 1024, m.save().len() / 1024, b.len() / 1024);
}
