//! Проверка фокуса и чутья. Последняя пятая часть каждого текста скрыта от
//! чутья при учёбе; вопросы берутся только оттуда.
//!
//! cargo run --release --example goal <папка памяти> [файл чутья]
//!
//! Развилка: после слова в книге есть несколько настоящих продолжений, цель
//! это слова через пять после окна; какая доля верных продолжений стоит первой.
//! Путь: начало и цель взяты в разных местах книги, окрестность цели скрыта;
//! доля путей, пришедших в соседство цели, и то же для чужой цели. «Ведёт»:
//! как часто путь считается приведшим, для настоящей цели и для случайных слов.
use axmv2::{disk::Disk, focus::{Focus, AHEAD}, sense::Sense, store::Id, Memory};

const TRIES: usize = 1200;
const WALKS: usize = 150;
/// Порог близости, при котором путь считается приведшим (только для замера).
const LEADS: f32 = 0.73;
/// Соседство цели, в местах ряда.
const NEAR: usize = 3000;

struct Dice(u64);
impl Dice { fn below(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 % n as u64) as usize } }

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let d = Disk::open(&a[0]).unwrap();
    let m: &Memory = &d.mem;
    let file = a.get(1).map(std::path::Path::new);
    let s = file.and_then(|f| Sense::load(f).unwrap()).unwrap_or_else(|| {
        let s = Sense::default().learn(m, 0.8, |k, n, l| eprintln!("круг {k} из {n}, потеря {l:.3}"));
        if let Some(f) = file { s.save(f).unwrap() }
        s
    });
    let mut r = Dice(88172645463325252);
    for p in m.pieces.iter().filter(|p| s.learned.contains(&p.hash)) {
        let edges = &m.rules[p.rule as usize].edges;
        let w: Vec<usize> = (p.start as usize..p.end as usize).filter(|&i| m.is_word_in(m.row[i], edges)).collect();
        let cut = w.len() * 4 / 5;
        if w.len() - cut < 10_000 { continue }
        println!("\n{} ({} слов)", p.name, w.len());
        let ids = |a: usize, b: usize| -> Vec<Id> { w[a..b].iter().map(|&i| m.row[i]).collect() };
        for l in [1, 3, 10, AHEAD] {
            let (mut n, mut chance, mut hit) = (0.0, 0.0, [0.0; 3]);
            for _ in 0..TRIES {
                let i = cut + r.below(w.len() - 80 - cut);
                let at: Vec<usize> = m.at(m.row[w[i]]).map(|x| x as usize).filter(|&x| x >= w[cut] && x < w[w.len() - 80] && x.abs_diff(w[i]) > 300).collect();
                if at.len() < 2 { continue }
                let mut other: Vec<usize> = (0..60).map(|_| at[r.below(at.len())]).collect();
                other.sort_unstable();
                other.dedup();
                while other.len() > 9 { other.swap_remove(r.below(other.len())); }
                let goal = ids(i + 1 + l + 5, i + 1 + l + 40);
                let (Some(back), Some(bare), Some(full)) = (Focus::of(m, None, &ids(i.saturating_sub(AHEAD), i)), Focus::of(m, None, &goal), Focus::of(m, Some(&s), &goal)) else { continue };
                n += 1.0;
                chance += 1.0 / (other.len() + 1) as f64;
                for (h, f) in hit.iter_mut().zip([&back, &bare, &full]) {
                    let own = f.window(w[i], l);
                    let v: Vec<f32> = other.iter().map(|&x| f.window(x, l)).collect();
                    if v.iter().all(|&x| x <= own) { *h += 1.0 / (1 + v.iter().filter(|&&x| x == own).count()) as f64 }
                }
            }
            println!("  развилка, окно {l:2}: наугад {:.3}, по началу {:.3}, цель словами {:.3}, цель с чутьём {:.3}", chance / n, hit[0] / n, hit[1] / n, hit[2] / n);
        }
        for len in [35, 12, 5] {
            let mut r = Dice(424242);
            let (mut n, mut came, mut alien, mut own, mut mixed) = (0.0, 0.0, 0.0, vec![], vec![]);
            let t = std::time::Instant::now();
            for _ in 0..WALKS {
                let mut far = || cut + 100 + r.below(w.len() - 300 - cut);
                let (from, to, foreign) = (far(), far(), far());
                if w[to].abs_diff(w[from]) < NEAR * 2 || w[foreign].abs_diff(w[to]) < NEAR * 2 { continue }
                let Some(mut f) = Focus::of(m, None, &ids(to, to + len)) else { continue };
                f.shun = Some((w[to - 60] as u32, w[to + 95] as u32));
                let Some(best) = f.paths_at(&[w[from]]).into_iter().next() else { continue };
                let end = best.parts.last().unwrap().0 as usize;
                n += 1.0;
                came += (end.abs_diff(w[to]) < NEAR) as u8 as f64;
                alien += (end.abs_diff(w[foreign]) < NEAR) as u8 as f64;
                own.push(best.reach);
                // Цель без смысла: слова, взятые из разных мест книги.
                let salad: Vec<Id> = (0..len).map(|_| m.row[w[r.below(w.len())]]).collect();
                if let Some(p) = Focus::of(m, None, &salad).and_then(|f| f.paths_at(&[w[from]]).into_iter().next()) { mixed.push(p.reach) }
            }
            let leads = |v: &[f32]| v.iter().filter(|&&x| x >= LEADS).count() as f64 / v.len() as f64;
            println!("  путь, цель {len:2} слов: пришёл к ней {:.3}, к чужой {:.3}; «ведёт» для цели {:.2}, для случайных слов {:.2}; {:.0} мс", came / n, alien / n, leads(&own), leads(&mixed), t.elapsed().as_millis() as f64 / n / 2.0);
        }
    }
}
