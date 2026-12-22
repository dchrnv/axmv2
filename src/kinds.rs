//! Типы данных. Паспорт:
//! кто: подсказки искалкам для знакомых видов данных;
//! принимает: начало куска;
//! отдаёт: тип и граничные знаки, которые для него известны заранее.
//!
//! Подсказка дополняет слепой поиск и не заменяет его: без типа искалки
//! работают сами. Вещи, рождённые по подсказке, помечены (`HINT`).

pub const SELF: u8 = 0;
pub const GAMES: u8 = 1;
pub const DENSE: u8 = 2;
pub const ALL: [(u8, &str, &str); 3] = [(SELF, "self", "сама"), (GAMES, "games", "партии"), (DENSE, "dense", "сплошное письмо")];

pub fn by_name(s: &str) -> Option<u8> { ALL.iter().find(|k| k.1 == s || k.2 == s).map(|k| k.0) }
pub fn title(k: u8) -> &'static str { ALL.iter().find(|x| x.0 == k).map_or("?", |x| x.2) }

/// Знаки, которые в этом типе данных разделяют слова.
pub fn borders(kind: u8) -> &'static str {
    match kind {
        GAMES => " \n\r\t.,;:\"[](){}",
        DENSE => " \n\r\t\u{3000}。，、；：？！﹔﹐﹕﹖﹗「」『』（）《》〈〉【】〔〕“”‘’…—·.,;:?!()[]\"",
        _ => "",
    }
}

pub fn detect(bytes: &[u8]) -> u8 {
    let mut cut = bytes.len().min(65_536);
    while cut < bytes.len() && bytes[cut] & 0xc0 == 0x80 { cut += 1 }
    let Ok(t) = std::str::from_utf8(&bytes[..cut]) else { return SELF };
    if games(t) { return GAMES }
    let (mut wide, mut space, mut all) = (0, 0, 0);
    for c in t.chars() {
        if c == '\n' || c == '\r' { continue }
        all += 1;
        if c.is_whitespace() { space += 1 } else if c.len_utf8() >= 3 { wide += 1 }
    }
    // Письмо из многобайтовых знаков почти без пробелов.
    if all >= 40 && wide * 10 > all * 6 && space * 10 < all { DENSE } else { SELF }
}

/// Запись партии: ходы го в скобках или нумерованные шахматные ходы.
fn games(t: &str) -> bool {
    let go = t.matches(";B[").count().min(t.matches(";W[").count());
    if go >= 3 && go * 40 > t.len().min(4000) / 10 { return true }
    let b = t.as_bytes();
    let (mut moves, mut i) = (0, 0);
    while i < b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && !b[i - 1].is_ascii_whitespace()) { i += 1; continue }
        while i < b.len() && b[i].is_ascii_digit() { i += 1 }
        let dot = i;
        while i < b.len() && (b[i] == b'.' || b[i] == b' ') && i < dot + 4 { i += 1 }
        if i == dot || b[dot] != b'.' { continue }
        let m = &b[i..(i + 3).min(b.len())];
        let ok = match m {
            [b'a'..=b'h', b'1'..=b'8', ..] | [b'a'..=b'h', b'x', _] | [b'O', b'-', b'O'] => true,
            [b'K' | b'Q' | b'R' | b'B' | b'N', c, ..] => matches!(c, b'a'..=b'h' | b'1'..=b'8' | b'x'),
            _ => false,
        };
        if ok { moves += 1 }
    }
    moves >= 3 && moves * 60 > t.len() / 4
}
