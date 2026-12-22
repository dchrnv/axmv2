//! Искалка знаков. Паспорт:
//! кто: первая искалка, работает на байтах;
//! принимает: байты куска;
//! отдаёт: сколько байтов занимает знак, начинающийся с байта каждого рода;
//! зовёт: kinds;
//! меняет: ничего;
//! не делает: не называет кодировку и не знает букв;
//! при замене: после замены память перечитывается (`reread`).
//!
//! Род байта это число единиц в его старших битах (полка битов). Кодировка не
//! названа заранее: искалка смотрит, всегда ли после байта данного рода идёт
//! одно и то же число байтов рода «10…». Если правило держится, знаки
//! многобайтовые; если нет, знаком остаётся байт.

pub type SignRule = [u8; 9];

pub fn learn(bytes: &[u8]) -> SignRule {
    let class = |b: u8| b.leading_ones() as usize;
    let mut runs = [[0u32; 8]; 9];
    let mut orphans = 0u32;
    let mut i = 0;
    while i < bytes.len() {
        let c = class(bytes[i]);
        let mut j = i + 1;
        while j < bytes.len() && class(bytes[j]) == 1 { j += 1 }
        if c == 1 { orphans += (j - i) as u32 } else if c > 1 && j < bytes.len() + (c == 2) as usize {
            runs[c][(j - i - 1).min(7)] += 1;
        }
        i = j;
    }
    let mut rule = [1u8; 9];
    let (mut good, mut all) = (0, orphans);
    for c in 2..9 {
        let (k, n) = runs[c].iter().enumerate().max_by_key(|x| x.1).map(|(k, n)| (k, *n)).unwrap();
        let total: u32 = runs[c].iter().sum();
        all += total;
        good += n;
        if n > 0 { rule[c] = k as u8 + 1 }
    }
    if all > 0 && (good as f64) < 0.99 * all as f64 { rule = [1; 9] }
    rule
}

/// Разрезать байты на знаки. Обрывок знака остаётся отдельными байтами.
/// `wrapped`: внутри обёртки JSON запись вроде `\n` тоже один знак.
pub fn cut(bytes: &[u8], rule: &SignRule, wrapped: bool, mut f: impl FnMut(&[u8])) {
    let mut i = 0;
    while i < bytes.len() {
        let e = if wrapped { crate::kinds::escape_len(&bytes[i..]) } else { 0 };
        if e > 0 { f(&bytes[i..i + e]); i += e; continue }
        let n = rule[bytes[i].leading_ones() as usize] as usize;
        let whole = i + n <= bytes.len() && bytes[i + 1..i + n].iter().all(|b| b.leading_ones() == 1);
        let n = if whole { n } else { 1 };
        f(&bytes[i..i + n]);
        i += n;
    }
}
