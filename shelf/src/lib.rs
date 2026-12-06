//! # axmg-kernel (`shelf`)
//!
//! Детерминированный движок ассоциативной памяти на базе Merkle DAG.
//!
//! Библиотека предоставляет высокоуровневый фасад [`Axmg`] для встраивания локальной памяти
//! в агентные системы, микросервисы и приложения без использования векторных баз данных и эмбеддингов.
//!
//! ## Быстрый старт
//!
//! ```rust
//! use axmg::Axmg;
//!
//! let mut memory = Axmg::in_memory();
//! let report = memory.ingest("Rust and Merkle DAG memory").unwrap();
//! assert_eq!(report.revolution, 1);
//!
//! let recall = memory.recall("Merkle", Some(3));
//! println!("Ассоциации: {}", recall.context_string);
//! ```
//!
//! Для глубокого руководства по интеграции см. `docs/GUIDE.md`.

pub mod context;
pub mod cooc;
pub mod death;
pub mod engine;
pub mod inverted;
pub mod merge;
pub mod ppmi;
#[cfg(test)]
mod naive_reference;
pub mod persist;
pub mod rng;
pub mod second_shelf;
pub mod store;
pub mod surprise;
pub mod walks;
pub mod wheel;
pub mod port;
pub mod recall;
pub mod recognizer;
pub mod utf8;

pub use death::{DeathLog, FocusConcept, FocusEvent, FocusSet, MarkOutcome, WeightCutOutcome};
pub use engine::{
    Axmg, AxmgBuilder, AxmgConfig, AxmgError, EngineStats, IngestReport, RecallResponse,
    TimelineEntry,
};
pub use merge::Sequence;
pub use persist::{load, load_all, save, save_all, LoadError};
pub use recall::{recall, recall_from_csr, RecallCandidate, RecallConfig, RecallResult};
pub use recognizer::StreamingRecognizer;
pub use store::{Store, TokenId};
pub use surprise::{
    classify_surprise, compute_surprise_score, s_growth, s_static, s_static_focused, surprise,
    SurpriseReport, SurpriseVerdict,
};
pub use wheel::{TurnReport, WheelState, REVOLUTION_CHUNK_BYTES};

/// Порог рождения пары (T в python-эталоне). Значение унаследовано из
/// принятой спеки этапа 1 (arch/этап 1/axmv2.py) — не варьировать тихо.
pub const BIRTH_THRESHOLD: u64 = 2;

/// Шаг 1 первого прохода: прочитать корпус, интернировать байты уровня 0,
/// потрогать счётчик каждого вхождения. Прямой порт
/// `step1_read_and_touch` из python-эталона.
pub fn read_and_touch(store: &mut Store, corpus_bytes: &[u8]) -> Vec<TokenId> {
    corpus_bytes
        .iter()
        .map(|&b| {
            let id = store.intern(0, &[b as u32]);
            store.touch(id);
            id
        })
        .collect()
}

/// Превратить одну единицу (байт или цельный символ UTF-8) в токен, при
/// необходимости рождая его. Байт даёт фабричный токен уровня 0, символ из
/// 2-4 байт даёт токен уровня 1 из его байтов.
pub(crate) fn intern_unit(store: &mut Store, unit: &[u8]) -> TokenId {
    if unit.len() == 1 {
        store.intern(0, &[unit[0] as u32])
    } else {
        let mut children = [0u32; 4];
        for (i, &b) in unit.iter().enumerate() {
            children[i] = b as u32;
        }
        store.intern(1, &children[..unit.len()])
    }
}

/// Как `read_and_touch`, но символы UTF-8 входят в последовательность
/// цельными единицами (2/3/4 байта), а байты вне кодировки остаются
/// одиночными байтами. Конец среза считается концом потока: оборванный
/// символ на краю выходит байтами. Вызывающий, который режет поток на
/// порции сам, режет по `utf8::safe_split_len`.
pub fn read_units_and_touch(store: &mut Store, bytes: &[u8]) -> Vec<TokenId> {
    let mut out = Vec::with_capacity(bytes.len());
    utf8::for_each_unit(bytes, |unit| {
        let id = intern_unit(store, unit);
        store.touch(id);
        out.push(id);
    });
    out
}

#[cfg(test)]
mod equivalence {
    //! Сверка нового O(n log n) алгоритма (merge::run) с прямым портом
    //! python-эталона (naive_reference::run) на маленьком входе — до
    //! применения на реальном корпусе. DEV_GUIDE, правило 11.
    use super::*;
    use std::collections::HashSet;

    fn distinct_fragments_at_or_above(store: &Store, threshold: u64) -> HashSet<Vec<u8>> {
        (0..store.len() as TokenId)
            .filter(|&id| store.level_of(id) >= 1 && store.count_of(id) >= threshold)
            .map(|id| store.bytes_of(id))
            .collect()
    }

    fn run_new(corpus: &[u8]) -> (Store, Vec<TokenId>) {
        let mut store = Store::new();
        store.init_factory();
        let ids = read_and_touch(&mut store, corpus);
        let seq = Sequence::from_ids(&store, ids);
        let out = merge::run(&mut store, seq, BIRTH_THRESHOLD, merge::TieBreak::BirthOrder);
        (store, out.ids)
    }

    fn run_naive(corpus: &[u8]) -> (Store, Vec<TokenId>) {
        let mut store = Store::new();
        store.init_factory();
        let ids = read_and_touch(&mut store, corpus);
        let out = naive_reference::run(&mut store, ids, BIRTH_THRESHOLD, 200);
        (store, out)
    }

    #[test]
    fn agrees_with_naive_reference_on_repeated_natural_text() {
        let corpus =
            b"the cat sat on the mat. the cat sat on the mat. the cat ran to the mat.";

        let (new_store, new_seq) = run_new(corpus);
        let (naive_store, naive_seq) = run_naive(corpus);

        assert_eq!(new_seq.len(), naive_seq.len(), "разная длина итоговой последовательности");

        let new_fragments = distinct_fragments_at_or_above(&new_store, BIRTH_THRESHOLD);
        let naive_fragments = distinct_fragments_at_or_above(&naive_store, BIRTH_THRESHOLD);
        assert_eq!(
            new_fragments, naive_fragments,
            "разный словарь составных токенов при пороге T={}",
            BIRTH_THRESHOLD
        );
    }

    #[test]
    fn agrees_with_naive_reference_on_short_repetitive_run() {
        // Короткий вход без тройных перекрытий одного байта подряд —
        // область, где формально доказанной эквивалентности достаточно.
        let corpus = b"ab ab cd cd ab cd ab cd";
        let (new_store, new_seq) = run_new(corpus);
        let (naive_store, naive_seq) = run_naive(corpus);
        assert_eq!(new_seq.len(), naive_seq.len());
        assert_eq!(
            distinct_fragments_at_or_above(&new_store, BIRTH_THRESHOLD),
            distinct_fragments_at_or_above(&naive_store, BIRTH_THRESHOLD)
        );
    }
}
