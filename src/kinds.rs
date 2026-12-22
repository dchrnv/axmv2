//! Типы данных. Паспорт:
//! кто: подсказки искалкам для знакомых видов данных;
//! принимает: начало куска;
//! отдаёт: тип и граничные знаки, которые для него известны заранее;
//! зовёт: -;
//! меняет: ничего;
//! не делает: не режет данные сам;
//! при замене: новый тип: номер в `ALL`, границы в `borders`, признак в `detect`; старые номера не менять, они записаны в файлах памяти.
//!
//! Подсказка дополняет слепой поиск и не заменяет его: без типа искалки
//! работают сами. Вещи, рождённые по подсказке, помечены (`HINT`).

pub const SELF: u8 = 0;
pub const GAMES: u8 = 1;
pub const DENSE: u8 = 2;
pub const JSON: u8 = 3;
pub const LIST: u8 = 4;
pub const ALL: [(u8, &str, &str); 5] = [(SELF, "self", "сама"), (GAMES, "games", "партии"), (DENSE, "dense", "сплошное письмо"), (JSON, "json", "JSON"), (LIST, "words", "набор слов")];

pub fn by_name(s: &str) -> Option<u8> { ALL.iter().find(|k| k.1 == s || k.2 == s).map(|k| k.0) }
pub fn title(k: u8) -> &'static str { ALL.iter().find(|x| x.0 == k).map_or("?", |x| x.2) }

/// Знаки, которые в этом типе данных разделяют слова.
pub fn borders(kind: u8) -> &'static str {
    match kind {
        GAMES => " \n\r\t.,;:\"[](){}",
        DENSE => " \n\r\t\u{3000}。，、；：？！﹔﹐﹕﹖﹗「」『』（）《》〈〉【】〔〕“”‘’…—·.,;:?!()[]\"",
        JSON => " \n\r\t\"{}[],:",
        LIST => " \n\r\t,;:—–()",
        _ => "",
    }
}
/// Обычный текст и набор слов хранят слова одного рода и учатся друг у друга.
pub fn akin(a: u8, b: u8) -> bool { a == b || matches!((a, b), (SELF, LIST) | (LIST, SELF)) }

/// Записи JSON, которые стоят на месте одного знака: сама запись и знак.
const ESCAPES: [(&[u8; 2], u8); 8] = [(b"\\n", b'\n'), (b"\\\"", b'"'), (b"\\\\", b'\\'), (b"\\/", b'/'), (b"\\t", b'\t'), (b"\\r", b'\r'), (b"\\b", 8), (b"\\f", 12)];

/// Длина записи знака в этом месте: 2 для `\n`, 6 для `\u0444`, 0 если записи нет.
pub fn escape_len(b: &[u8]) -> usize {
    match b {
        [b'\\', b'u', h @ ..] if h.len() >= 4 && h[..4].iter().all(u8::is_ascii_hexdigit) => 6,
        [b'\\', c, ..] if ESCAPES.iter().any(|e| e.0[1] == *c) => 2,
        _ => 0,
    }
}
/// Запись, под которой знак лежит внутри обёртки.
pub fn escaped(sign: &[u8]) -> Option<&'static [u8]> {
    let [c] = sign else { return None };
    ESCAPES.iter().find(|e| e.1 == *c).map(|e| &e.0[..])
}
/// Записи, которые разделяют слова.
pub fn escaped_borders() -> impl Iterator<Item = &'static [u8]> { ESCAPES.iter().map(|e| &e.0[..]) }

/// Снять обёртку для показа. В памяти остаются исходные байты.
pub fn unwrap(t: &str) -> String {
    let b = t.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        match escape_len(&b[i..]) {
            2 => { out.push(ESCAPES.iter().find(|e| e.0[1] == b[i + 1]).unwrap().1); i += 2 }
            6 => {
                let code = |i: usize| u32::from_str_radix(&t[i + 2..i + 6], 16).unwrap_or(0xfffd);
                let (mut c, mut n) = (code(i), 6);
                // Знаки за пределами 16 битов записаны двумя половинами.
                if (0xd800..0xdc00).contains(&c) && escape_len(&b[i + 6..]) == 6 {
                    let d = code(i + 6);
                    if (0xdc00..0xe000).contains(&d) { c = 0x10000 + ((c - 0xd800) << 10) + (d - 0xdc00); n = 12 }
                }
                let mut s = [0; 4];
                out.extend(char::from_u32(c).unwrap_or('\u{fffd}').encode_utf8(&mut s).bytes());
                i += n;
            }
            _ => { out.push(b[i]); i += 1 }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn detect(bytes: &[u8]) -> u8 {
    let mut cut = bytes.len().min(65_536);
    while cut < bytes.len() && bytes[cut] & 0xc0 == 0x80 { cut += 1 }
    let Ok(t) = std::str::from_utf8(&bytes[..cut]) else { return SELF };
    if games(t) { return GAMES }
    if t.trim_start().starts_with(['{', '[']) && t.matches("\":").count() >= 3 { return JSON }
    if list(t) { return LIST }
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

/// Набор слов: короткие строки из одних букв, слова и формы через запятую или
/// тире. Порядок в таком списке предсказуем, и слепая искалка границ в нём
/// слепнет: соседние строки начинаются одинаково.
fn list(t: &str) -> bool {
    let (mut rows, mut good, mut bits, mut words) = (0, 0, 0, 0);
    for l in t.lines().map(str::trim).filter(|l| !l.is_empty()) {
        rows += 1;
        if !l.chars().all(|c| c.is_alphabetic() || " ,;—–-()'’".contains(c)) { continue }
        let (mut b, mut w) = (0, 0);
        for q in l.split([',', ';', '—', '–', '(', ')']) {
            let n = q.split_whitespace().count();
            if n > 0 { b += 1; w += n }
        }
        if b > 0 && w <= b * 2 + 1 { good += 1; bits += b; words += w }
    }
    rows >= 20 && good * 10 >= rows * 8 && words * 10 <= bits * 18
}
