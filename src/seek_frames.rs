//! Искалка узоров. Паспорт:
//! кто: находит место, где кусок вернулся с заменой, и записывает его строение без имён;
//! принимает: ряд слов;
//! отдаёт: узор (строение) и два места, где он виден;
//! зовёт: -;
//! меняет: ничего;
//! не делает: не судит, похожи ли заменённые слова; не различает языков и предметов;
//! при замене: проверка `--example frames`: в перемешанном ряду узоров обязано быть во много раз меньше.
//!
//! Строение это чередование четырёх шагов: `=` то же самое, `~` заменено, `+`
//! вставлено, `-` пропущено. Длины шагов и сдвиг в узор не входят, поэтому
//! разных узоров мало: «в этом теле живёт … в этом доме живёт» и «Катха
//! Упанишад … Катха ча Упанишад» это `=~=` и `=+=` на любом языке. Замена
//! засчитывается, только если с обеих сторон от неё стоит то же самое.
//!
//! Засчитывается порядок, а не соседство: то, что слово недавно уже было,
//! ничего не стоит; стоит то, что оно вернулось на своё место среди всех
//! недавних. Поэтому перемешанный ряд узоров почти не даёт.

/// Как далеко назад видно, в словах.
pub const BACK: usize = 64;
/// Заменённый кусок не длиннее этого.
const SLOT: usize = 3;
/// Больше стольких замен в одном узоре не ищется.
const SLOTS: usize = 6;
/// Сколько битов должно сэкономить то же самое сверх цены самого узора.
const GAIN: f32 = 6.0;

/// Шаг: сколько слов в первом ряду и сколько во втором.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step { pub same: bool, pub a: u8, pub b: u8 }
/// Встреча узора: начала обоих рядов и шаги.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame { pub a: u32, pub b: u32, pub steps: Vec<Step>, pub gain: f32 }
impl Frame {
    /// Узор без имён, длин и сдвига.
    pub fn form(&self) -> String { self.steps.iter().map(|s| match (s.same, s.a, s.b) { (true, ..) => '=', (_, 0, _) => '+', (_, _, 0) => '-', _ => '~' }).collect() }
    /// Сколько слов занимает каждый ряд.
    pub fn len(&self) -> (usize, usize) { self.steps.iter().fold((0, 0), |l, s| (l.0 + s.a as usize, l.1 + s.b as usize)) }
    pub fn is_empty(&self) -> bool { self.steps.is_empty() }
}

/// Все узоры ряда, второй ряд за вторым, без наложений.
pub fn seek(row: &[u32]) -> Vec<Frame> { seek_from(row, GAIN) }
pub fn seek_from(row: &[u32], least: f32) -> Vec<Frame> {
    let mut last: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    // Предыдущее место того же слова.
    let before: Vec<usize> = row.iter().enumerate().map(|(i, &w)| last.insert(w, i).unwrap_or(usize::MAX)).collect();
    // Сколько битов сообщает возвращение: из скольких недавних мест выбрано это.
    let cost: Vec<f32> = (0..row.len()).map(|i| {
        let (mut n, mut j) = (0, before[i]);
        while j != usize::MAX && i - j <= BACK { n += 1; j = before[j] }
        (BACK as f32 / n.max(1) as f32).log2()
    }).collect();
    let mut out: Vec<Frame> = vec![];
    let mut i = 0;
    while i < row.len() {
        let mut best: Option<Frame> = None;
        let mut j = before[i];
        while j != usize::MAX && i - j <= BACK {
            if let Some(f) = grow(row, &cost, j, i, least) { if best.as_ref().is_none_or(|b| f.gain > b.gain) { best = Some(f) } }
            j = before[j];
        }
        match best { Some(f) => { i += f.len().1; out.push(f) } None => i += 1 }
    }
    out
}

/// Нарастить узор от двух одинаковых слов: первый ряд не заходит на второй.
fn grow(row: &[u32], cost: &[f32], a: usize, b: usize, least: f32) -> Option<Frame> {
    // Одинаковое подряд; и сколько битов оно сберегло.
    let same = |mut x: usize, mut y: usize| { let mut g = 0.0; let from = x; while x < b && y < row.len() && row[x] == row[y] { g += cost[y]; x += 1; y += 1 } (x - from, g) };
    let (n, g) = same(a, b);
    let mut steps = vec![Step { same: true, a: n.min(255) as u8, b: n.min(255) as u8 }];
    if n > 255 { return None }
    let (mut x, mut y) = (a + n, b + n);
    // Первое слово лишь указывает, с каким из прежних мест сравнивать.
    let mut gain = g - (BACK as f32).log2();
    let mut top = (f32::MIN, 1);
    for _ in 0..SLOTS {
        let mut best: Option<(f32, usize, usize, usize)> = None;
        for p in 0..=SLOT { for q in 0..=SLOT {
            if p + q == 0 || x + p >= b || y + q >= row.len() || row[x + p] != row[y + q] { continue }
            // Замена короче там, где внутри неё уже стоит то же самое.
            if (0..p.min(q)).any(|k| row[x + k] == row[y + k]) { continue }
            let (n, g) = same(x + p, y + q);
            // Цена замены: её размеры, и сами новые слова ничего не сберегают.
            let g = g - ((SLOT + 1) as f32 * (SLOT + 1) as f32).log2();
            if n <= 255 && best.is_none_or(|b| g > b.0) { best = Some((g, p, q, n)) }
        } }
        let Some((g, p, q, n)) = best else { break };
        steps.push(Step { same: false, a: p as u8, b: q as u8 });
        steps.push(Step { same: true, a: n as u8, b: n as u8 });
        (x, y, gain) = (x + p + n, y + q + n, gain + g);
        if gain > top.0 { top = (gain, steps.len()) }
    }
    steps.truncate(top.1);
    (steps.len() > 1 && top.0 >= least).then_some(Frame { a: a as u32, b: b as u32, steps, gain: top.0 })
}
