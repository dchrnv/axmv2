//! Сборка цельных символов UTF-8 из потока байтов.
//!
//! Единица нижнего уровня axmv2: либо один байт (ASCII, а также любой байт,
//! не входящий в корректную последовательность UTF-8), либо цельная
//! корректная последовательность из 2, 3 или 4 байт (один символ). Это
//! знание о КОДИРОВКЕ, а не о языке: словарей и правил письменности здесь
//! нет. Назначение: слияние пар не должно разрезать букву пополам.
//!
//! Корректность последовательностей совпадает со стандартной (`std`):
//! запрещены сверхдлинные формы (C0, C1), суррогаты (U+D800..U+DFFF),
//! значения выше U+10FFFF. Некорректные и оборванные байты выходят
//! по одному как одиночные байты.

/// Потоковый сборщик. Состояние (недособранный символ) переносится между
/// вызовами `push`, поэтому результат не зависит от того, как поток
/// нарезан на куски.
#[derive(Debug, Clone, Default)]
pub struct Utf8Assembler {
    buf: [u8; 4],
    len: usize,
    need: usize,
}

impl Utf8Assembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Есть ли недособранный символ (начало последовательности без конца).
    pub fn is_pending(&self) -> bool {
        self.len > 0
    }

    fn second_byte_ok(lead: u8, b: u8) -> bool {
        match lead {
            0xE0 => (0xA0..=0xBF).contains(&b),
            0xED => (0x80..=0x9F).contains(&b),
            0xF0 => (0x90..=0xBF).contains(&b),
            0xF4 => (0x80..=0x8F).contains(&b),
            _ => (0x80..=0xBF).contains(&b),
        }
    }

    fn start(&mut self, lead: u8, need: usize) {
        self.buf[0] = lead;
        self.len = 1;
        self.need = need;
    }

    /// Подать байт. `emit` вызывается для каждой готовой единицы: срез из
    /// одного байта или цельный символ из 2-4 байт.
    pub fn push<F: FnMut(&[u8])>(&mut self, b: u8, emit: &mut F) {
        if self.len > 0 {
            let ok = if self.len == 1 {
                Self::second_byte_ok(self.buf[0], b)
            } else {
                (0x80..=0xBF).contains(&b)
            };
            if ok {
                self.buf[self.len] = b;
                self.len += 1;
                if self.len == self.need {
                    let n = self.len;
                    let unit = self.buf;
                    self.len = 0;
                    self.need = 0;
                    emit(&unit[..n]);
                }
                return;
            }
            // Последовательность оборвалась: накопленные байты выходят по одному
            self.flush(&mut *emit);
        }
        match b {
            0x00..=0x7F => emit(&[b]),
            0xC2..=0xDF => self.start(b, 2),
            0xE0..=0xEF => self.start(b, 3),
            0xF0..=0xF4 => self.start(b, 4),
            _ => emit(&[b]),
        }
    }

    /// Отдать недособранные байты как одиночные байты (конец потока или
    /// оборванная последовательность).
    pub fn flush<F: FnMut(&[u8])>(&mut self, emit: &mut F) {
        let n = self.len;
        let buf = self.buf;
        self.len = 0;
        self.need = 0;
        for i in 0..n {
            emit(&buf[i..i + 1]);
        }
    }
}

/// Разобрать срез целиком (конец среза считается концом потока).
pub fn for_each_unit<F: FnMut(&[u8])>(bytes: &[u8], mut emit: F) {
    let mut asm = Utf8Assembler::new();
    for &b in bytes {
        asm.push(b, &mut emit);
    }
    asm.flush(&mut emit);
}

/// Наибольшая длина `<= max_len`, по которой срез можно разрезать, не
/// разорвав корректный символ. Если `max_len >= bytes.len()`, возвращает
/// длину среза. Если подходящей границы нет (данные не UTF-8 или
/// `max_len` меньше длины одного символа), возвращает `max_len`.
/// Нужна вызывающим, которые режут поток на порции сами.
pub fn safe_split_len(bytes: &[u8], max_len: usize) -> usize {
    if max_len >= bytes.len() {
        return bytes.len();
    }
    let is_continuation = |b: u8| (0x80..=0xBF).contains(&b);
    let mut cut = max_len;
    let mut back = 0;
    while cut > 0 && back < 3 && is_continuation(bytes[cut]) {
        cut -= 1;
        back += 1;
    }
    if cut == 0 || is_continuation(bytes[cut]) {
        max_len
    } else {
        cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for_each_unit(bytes, |u| out.push(u.to_vec()));
        out
    }

    #[test]
    fn ascii_and_cyrillic_split_into_whole_characters() {
        let u = units("aб я".as_bytes());
        assert_eq!(
            u,
            vec![
                b"a".to_vec(),
                "б".as_bytes().to_vec(),
                b" ".to_vec(),
                "я".as_bytes().to_vec()
            ]
        );
    }

    #[test]
    fn three_and_four_byte_characters_stay_whole() {
        let u = units("日🙂".as_bytes());
        assert_eq!(u.len(), 2);
        assert_eq!(u[0].len(), 3);
        assert_eq!(u[1].len(), 4);
    }

    #[test]
    fn invalid_and_truncated_bytes_come_out_one_by_one() {
        // 0x90 сам по себе, 0xD0 без продолжения в конце, 0xFF, затем 0xC0 (запрещён)
        let u = units(&[0x90, b'a', 0xFF, 0xC0, 0x80, 0xD0]);
        assert_eq!(
            u,
            vec![vec![0x90], vec![b'a'], vec![0xFF], vec![0xC0], vec![0x80], vec![0xD0]]
        );
    }

    #[test]
    fn interrupted_sequence_flushes_then_reprocesses_current_byte() {
        // Лид 0xD0, затем ASCII 'x': лид выходит байтом, 'x' обрабатывается заново
        let u = units(&[0xD0, b'x', 0xD0, 0xB0]);
        assert_eq!(u, vec![vec![0xD0], vec![b'x'], vec![0xD0, 0xB0]]);
    }

    #[test]
    fn overlong_and_surrogates_are_not_characters() {
        // E0 80 80 (сверхдлинная), ED A0 80 (суррогат): ни то ни другое не символ
        for bad in [[0xE0u8, 0x80, 0x80], [0xED, 0xA0, 0x80]] {
            let u = units(&bad);
            assert!(u.iter().all(|x| x.len() == 1), "{bad:?} не должно собираться в символ");
        }
    }

    #[test]
    fn agrees_with_std_on_pseudo_random_bytes() {
        // Детерминированный генератор без внешних зависимостей
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..2000 {
            let len = (next() % 24) as usize;
            let bytes: Vec<u8> = (0..len)
                .map(|_| match next() % 4 {
                    0 => (next() % 128) as u8,
                    1 => 0xC0 + (next() % 0x40) as u8,
                    _ => 0x80 + (next() % 0x80) as u8,
                })
                .collect();
            let got = units(&bytes);
            // Склейка единиц равна входу
            let joined: Vec<u8> = got.iter().flatten().copied().collect();
            assert_eq!(joined, bytes);
            // Каждая многобайтовая единица это ровно один корректный символ
            for u in &got {
                if u.len() > 1 {
                    let s = std::str::from_utf8(u).expect("единица должна быть корректным UTF-8");
                    assert_eq!(s.chars().count(), 1);
                }
            }
            // Сверка с std: корректные символы ровно те, что std считает корректными
            let mut std_units: Vec<Vec<u8>> = Vec::new();
            for chunk in bytes.utf8_chunks() {
                for ch in chunk.valid().chars() {
                    let mut b = [0u8; 4];
                    std_units.push(ch.encode_utf8(&mut b).as_bytes().to_vec());
                }
                for &b in chunk.invalid() {
                    std_units.push(vec![b]);
                }
            }
            assert_eq!(got, std_units, "расхождение со std на {bytes:?}");
        }
    }

    #[test]
    fn chunked_feeding_gives_same_units() {
        let text = "Привет, мир! 日本語 🙂 end".as_bytes();
        let whole = units(text);
        for step in [1usize, 2, 3, 5] {
            let mut asm = Utf8Assembler::new();
            let mut out: Vec<Vec<u8>> = Vec::new();
            for chunk in text.chunks(step) {
                for &b in chunk {
                    asm.push(b, &mut |u: &[u8]| out.push(u.to_vec()));
                }
            }
            asm.flush(&mut |u: &[u8]| out.push(u.to_vec()));
            assert_eq!(out, whole, "шаг {step}");
        }
    }

    #[test]
    fn safe_split_never_cuts_a_character() {
        let text = "ok Привет, мир! 日本語 🙂 конец".as_bytes();
        for max in 4..text.len() {
            let cut = safe_split_len(text, max);
            assert!(cut <= max && cut > 0, "max={max} cut={cut}");
            let head = &text[..cut];
            assert!(std::str::from_utf8(head).is_ok(), "max={max}: голова не корректный UTF-8");
        }
        assert_eq!(safe_split_len(text, text.len() + 10), text.len());
    }
}
