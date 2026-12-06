//! # StreamingRecognizer — Потоковое распознавание на базе Merkle DAG
//!
//! Реализует инкрементальную свёртку потока сырых байт произвольного размера
//! в последовательность токенов на основе существующего Merkle DAG хранилища (`Store`).
//!
//! Инварианты:
//! 1. **Zero-mutation (Read-only):** Распознаватель не создает новых токенов в `Store` (только `lookup`).
//! 2. **Побитовый детерминизм:** Результат распознавания идентичен независимо от того,
//!    подаются ли байты по 1 байту, произвольными чанками или всем срезом целиком.
//! 3. **Каскадная редукция:** Новые токены редуцируются на стеке до сходимости влево,
//!    обеспечивая эквивалентность каноническому жадному лево-ассоциативному разбору за O(N).

use crate::store::{Store, TokenId};
use crate::utf8::Utf8Assembler;
use std::collections::HashSet;

pub struct StreamingRecognizer<'a> {
    store: &'a Store,
    stack: Vec<TokenId>,
    focused: Option<&'a HashSet<TokenId>>,
    /// Недособранный символ UTF-8 между вызовами `feed_bytes`.
    asm: Utf8Assembler,
}

/// Каскадная редукция вершины стека до сходимости влево.
fn reduce_stack(store: &Store, focused: Option<&HashSet<TokenId>>, stack: &mut Vec<TokenId>) {
    loop {
        let len = stack.len();
        if len < 2 {
            break;
        }
        let a = stack[len - 2];
        let b = stack[len - 1];
        let level = store.level_of(a).max(store.level_of(b)) + 1;
        if let Some(composite_id) = store.lookup(level, &[a, b]) {
            let usable = focused.is_none_or(|f| f.contains(&composite_id));
            if usable {
                stack.pop();
                stack.pop();
                stack.push(composite_id);
                continue;
            }
        }
        break;
    }
}

/// Подать готовую единицу (байт или цельный символ). Символ, которого нет
/// в сторе (или который вне фокуса), подаётся отдельными байтами.
fn push_unit(store: &Store, focused: Option<&HashSet<TokenId>>, stack: &mut Vec<TokenId>, unit: &[u8]) {
    if unit.len() > 1 {
        let mut children = [0u32; 4];
        for (i, &b) in unit.iter().enumerate() {
            children[i] = b as u32;
        }
        if let Some(id) = store.lookup(1, &children[..unit.len()]) {
            if focused.is_none_or(|f| f.contains(&id)) {
                stack.push(id);
                reduce_stack(store, focused, stack);
                return;
            }
        }
    }
    for &b in unit {
        stack.push(b as TokenId);
        reduce_stack(store, focused, stack);
    }
}

impl<'a> StreamingRecognizer<'a> {
    pub fn new(store: &'a Store) -> Self {
        Self {
            store,
            stack: Vec::new(),
            focused: None,
            asm: Utf8Assembler::new(),
        }
    }

    pub fn with_focus(store: &'a Store, focused: &'a HashSet<TokenId>) -> Self {
        Self {
            store,
            stack: Vec::new(),
            focused: Some(focused),
            asm: Utf8Assembler::new(),
        }
    }

    /// Подать один токен в распознаватель и выполнить каскадную редукцию на стеке.
    /// Не смешивать с `feed_bytes` внутри недособранного символа.
    pub fn feed_token(&mut self, token: TokenId) {
        self.stack.push(token);
        reduce_stack(self.store, self.focused, &mut self.stack);
    }

    /// Подать срез токенов в распознаватель.
    pub fn feed_tokens(&mut self, tokens: &[TokenId]) {
        for &t in tokens {
            self.feed_token(t);
        }
    }

    /// Подать срез байт в распознаватель. Байты собираются в цельные символы
    /// UTF-8; символ, разорванный границей среза, достраивается следующим
    /// вызовом, поэтому результат не зависит от нарезки потока на куски.
    pub fn feed_bytes(&mut self, bytes: &[u8]) {
        let Self { store, stack, focused, asm } = self;
        let store: &Store = store;
        let focused = *focused;
        for &b in bytes {
            asm.push(b, &mut |unit: &[u8]| push_unit(store, focused, stack, unit));
        }
    }

    /// Отдать недособранные байты как одиночные (конец потока).
    fn flush_pending(&mut self) {
        let Self { store, stack, focused, asm } = self;
        let store: &Store = store;
        let focused = *focused;
        asm.flush(&mut |unit: &[u8]| push_unit(store, focused, stack, unit));
    }

    /// Текущий срез токенов в стеке.
    pub fn as_slice(&self) -> &[TokenId] {
        &self.stack
    }

    /// Число токенов в стеке.
    pub fn len(&self) -> usize {
        self.stack.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    /// Очистить стек и недособранный символ.
    pub fn clear(&mut self) {
        self.stack.clear();
        self.asm = Utf8Assembler::new();
    }

    /// Забрать накопленные токены, очистив внутренний стек. Недособранный
    /// символ остаётся в сборщике и достраивается следующим `feed_bytes`.
    pub fn drain(&mut self) -> Vec<TokenId> {
        std::mem::take(&mut self.stack)
    }

    /// Завершить поток и вернуть итоговую последовательность токенов.
    /// Оборванный на конце потока символ выходит одиночными байтами.
    pub fn finish(mut self) -> Vec<TokenId> {
        self.flush_pending();
        self.stack
    }

    /// Одномоментное распознавание среза байт.
    pub fn recognize(store: &'a Store, bytes: &[u8]) -> Vec<TokenId> {
        Self::recognize_focused(store, bytes, None)
    }

    /// Одномоментное распознавание среза байт с учетом активного фокуса.
    pub fn recognize_focused(
        store: &'a Store,
        bytes: &[u8],
        focused: Option<&'a HashSet<TokenId>>,
    ) -> Vec<TokenId> {
        let mut recognizer = match focused {
            Some(f) => Self::with_focus(store, f),
            None => Self::new(store),
        };
        recognizer.feed_bytes(bytes);
        recognizer.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge::TieBreak;
    use crate::wheel::WheelState;

    fn build_test_store() -> (Store, TokenId, TokenId, TokenId) {
        let mut store = Store::new();
        store.init_factory();
        let a = b'a' as TokenId;
        let b = b'b' as TokenId;
        let c = b'c' as TokenId;
        let ab = store.intern(1, &[a, b]);
        let bc = store.intern(1, &[b, c]);
        let abc = store.intern(2, &[ab, c]);
        (store, ab, bc, abc)
    }

    #[test]
    fn test_streaming_matches_one_shot() {
        let (store, _ab, _bc, abc) = build_test_store();

        // 1. One shot
        let tokens_one_shot = StreamingRecognizer::recognize(&store, b"abc");
        assert_eq!(tokens_one_shot, vec![abc]);

        // 2. Feed byte by byte
        let mut recognizer = StreamingRecognizer::new(&store);
        recognizer.feed_bytes(b"a");
        recognizer.feed_bytes(b"b");
        recognizer.feed_bytes(b"c");
        let tokens_stream = recognizer.finish();
        assert_eq!(tokens_stream, vec![abc]);
    }

    #[test]
    fn test_arbitrary_chunk_sizes_equivalence() {
        let mut wheel = WheelState::new();
        wheel.turn(b"the cat sat on the mat. the cat sat on the mat.", 2, TieBreak::BirthOrder);
        let store = &wheel.store;

        let input = b"the cat sat on the mat. the cat sat on the mat.";

        let canonical = StreamingRecognizer::recognize(store, input);

        // По 1 байту
        let mut rec1 = StreamingRecognizer::new(store);
        for &b in input {
            rec1.feed_bytes(&[b]);
        }
        assert_eq!(rec1.finish(), canonical, "не совпадает при подаче по 1 байту");

        // Чанками по 3 байта
        let mut rec3 = StreamingRecognizer::new(store);
        for chunk in input.chunks(3) {
            rec3.feed_bytes(chunk);
        }
        assert_eq!(rec3.finish(), canonical, "не совпадает при чанках по 3 байта");

        // Чанками по 7 байт
        let mut rec7 = StreamingRecognizer::new(store);
        for chunk in input.chunks(7) {
            rec7.feed_bytes(chunk);
        }
        assert_eq!(rec7.finish(), canonical, "не совпадает при чанках по 7 байт");
    }

    #[test]
    fn test_focused_filter_respects_allowed_set() {
        let (store, ab, _bc, abc) = build_test_store();

        // Если разрешен только ab, abc не может быть собран
        let mut focused = HashSet::new();
        focused.insert(ab);

        let tokens = StreamingRecognizer::recognize_focused(&store, b"abc", Some(&focused));
        assert_eq!(tokens, vec![ab, b'c' as TokenId]);

        // Если разрешен и abc
        focused.insert(abc);
        let tokens_full = StreamingRecognizer::recognize_focused(&store, b"abc", Some(&focused));
        assert_eq!(tokens_full, vec![abc]);
    }

    #[test]
    fn cyrillic_tokens_never_split_a_character_and_chunking_is_invariant() {
        let mut wheel = WheelState::new();
        let text = "привет мир. привет мир. привет, мир! привет мир. ".repeat(4);
        wheel.turn(text.as_bytes(), 2, TieBreak::BirthOrder);
        let store = &wheel.store;

        let mut composites = 0;
        for id in 256..store.len() as TokenId {
            let bytes = store.bytes_of(id);
            assert!(
                std::str::from_utf8(&bytes).is_ok(),
                "токен id={id} содержит разрезанную букву: {bytes:?}"
            );
            composites += 1;
        }
        assert!(composites > 10, "тест бессмыслен без составных токенов");

        let input = text.as_bytes();
        let canonical = StreamingRecognizer::recognize(store, input);
        for step in [1usize, 2, 3, 5] {
            let mut rec = StreamingRecognizer::new(store);
            for chunk in input.chunks(step) {
                rec.feed_bytes(chunk);
            }
            assert_eq!(rec.finish(), canonical, "нарезка по {step} байт даёт другой результат");
        }
        // Последовательность раскрывается ровно в поданные байты
        let expanded: Vec<u8> = canonical.iter().flat_map(|&id| store.bytes_of(id)).collect();
        assert_eq!(expanded, input);
    }

    #[test]
    fn truncated_character_at_stream_end_comes_out_as_bytes() {
        let mut store = Store::new();
        store.init_factory();
        // "я" = D1 8F; подаём только лидирующий байт
        let tokens = StreamingRecognizer::recognize(&store, &[b'a', 0xD1]);
        assert_eq!(tokens, vec![b'a' as TokenId, 0xD1 as TokenId]);
    }

    #[test]
    fn test_drain_and_continue() {
        let (store, ab, _bc, _abc) = build_test_store();
        let mut rec = StreamingRecognizer::new(&store);

        rec.feed_bytes(b"ab");
        let out1 = rec.drain();
        assert_eq!(out1, vec![ab]);
        assert!(rec.is_empty());

        rec.feed_bytes(b"ab");
        let out2 = rec.finish();
        assert_eq!(out2, vec![ab]);
    }
}
