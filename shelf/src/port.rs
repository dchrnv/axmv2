//! # Шаг 14 — Порт и Умеренность (XIV / Moderation)
//!
//! Первый шаг Третьего Септенера (XV–XXI).
//! Порт — read-only интерфейс ядра к внешнему миру, опирающийся на
//! снапшот последнего сохранённого состояния («мир последнего сна»).
//!
//! Инварианты:
//! 1. **Read-Only**: снапшот не мутируется при чтении; распознавание
//!    только ищет (`Store::lookup`), не рождает.
//! 2. **Приём = Фокус**: входящие события через порт создают запись `Focus` в `DeathLog`.
//! 3. **Умеренность (XIV)**: отсечение крайностей перед передачей кандидатов
//!    дальше (см. `Moderator`).
//!
//! Распознавание — тот же `StreamingRecognizer`, что в остальном ядре, поэтому
//! порт и движок видят одни и те же токены, а символы UTF-8 не режутся.

use std::io;
use std::path::Path;

use crate::death::DeathLog;
use crate::persist::{self, LoadError};
use crate::recognizer::StreamingRecognizer;
use crate::store::{Store, TokenId};
use crate::surprise::{surprise, SurpriseReport};

/// Ошибки при работе с Портом.
#[derive(Debug)]
pub enum PortError {
    Io(io::Error),
    Load(LoadError),
}

impl From<io::Error> for PortError {
    fn from(err: io::Error) -> Self {
        PortError::Io(err)
    }
}

impl From<LoadError> for PortError {
    fn from(err: LoadError) -> Self {
        PortError::Load(err)
    }
}

/// Конфигурация Умеренности (XIV).
#[derive(Debug, Clone)]
pub struct ModeratorConfig {
    /// Составной токен со счётчиком меньше этого считается холодным сиротой
    /// и отсекается. Счётчик составного токена — число замен пар при
    /// слиянии, а не частота в потоке: токен, целиком поглощённый
    /// родителем, имеет 0 при любой реальной частоте. Поэтому правило по
    /// умолчанию выключено (0); включать его осмысленно при другой семантике
    /// счётчиков. Default: 0
    pub min_count: u64,
    /// Составной токен, чей счётчик не меньше этой доли от максимального
    /// счётчика среди составных токенов стора, считается фоновым шумом
    /// (гипер-насыщение) и отсекается: при 0.95 уходит самый частый хвост
    /// распределения. Значение > 1.0 отключает правило. Default: 0.95
    pub max_saturation_ratio: f64,
}

impl Default for ModeratorConfig {
    fn default() -> Self {
        Self {
            min_count: 0,
            max_saturation_ratio: 0.95,
        }
    }
}

/// Максимальный счётчик среди составных токенов (уровень >= 1); 0, если их нет.
pub fn max_composite_count(store: &Store) -> u64 {
    (0..store.len() as TokenId)
        .filter(|&id| store.level_of(id) > 0)
        .map(|id| store.count_of(id))
        .max()
        .unwrap_or(0)
}

/// Модуль Умеренности (XIV / Moderation).
/// Отрезает крайности распределения: холодные хвосты и перенасыщенный фон.
/// Фабричный уровень 0 пропускается всегда (дно, держит идентичность байтов).
#[derive(Debug, Clone, Default)]
pub struct Moderator {
    pub config: ModeratorConfig,
}

impl Moderator {
    pub fn new(config: ModeratorConfig) -> Self {
        Self { config }
    }

    /// Фильтрует кандидатов. Считает максимум по стору на каждый вызов; для
    /// потока вызовов используйте `moderate_with` с заранее посчитанным `max_count`.
    pub fn moderate(&self, candidates: &[TokenId], store: &Store) -> Vec<TokenId> {
        self.moderate_with(candidates, store, max_composite_count(store))
    }

    pub fn moderate_with(&self, candidates: &[TokenId], store: &Store, max_count: u64) -> Vec<TokenId> {
        let saturation_floor = (max_count as f64) * self.config.max_saturation_ratio;
        candidates
            .iter()
            .copied()
            .filter(|&id| {
                if store.level_of(id) == 0 {
                    return true;
                }
                let (_level, children) = store.get(id);
                if children.is_empty() {
                    return false;
                }
                let count = store.count_of(id);
                if count < self.config.min_count {
                    return false;
                }
                let saturated = max_count > 0 && (count as f64) >= saturation_floor;
                !saturated
            })
            .collect()
    }
}

/// Приём внешнего байтового потока: распознать (read-only), отфильтровать
/// Умеренностью, внести в фокус. Общая часть `Port` и фасада движка.
pub fn receive_and_focus(
    store: &Store,
    death_log: &mut DeathLog,
    moderator: &Moderator,
    input: &[u8],
    revolution: u64,
) -> Vec<TokenId> {
    let raw = StreamingRecognizer::recognize(store, input);
    let moderated = moderator.moderate(&raw, store);
    for &id in &moderated {
        death_log.focus(id, revolution);
    }
    moderated
}

/// Read-only снапшот памяти («мир последнего сна»).
pub struct PortSnapshot {
    store: Store,
    max_count: u64,
}

impl PortSnapshot {
    /// Создает снапшот на основе имеющегося Store.
    pub fn from_store(store: Store) -> Self {
        let max_count = max_composite_count(&store);
        Self { store, max_count }
    }

    /// Открывает сохранённую базу (redb, формат `persist::save_all`) и читает из неё
    /// стор вместе со счётчиками. Лог фокуса из файла возвращается отдельно.
    pub fn open(path: &Path) -> Result<(Self, DeathLog), PortError> {
        let (store, death_log) = persist::load_all(path)?;
        Ok((Self::from_store(store), death_log))
    }

    /// Ссылка на read-only Store.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Максимальный счётчик среди составных токенов (для Умеренности).
    pub fn max_count(&self) -> u64 {
        self.max_count
    }

    /// Оценка Surprise (S-static и S-growth) для входящих байт.
    pub fn evaluate_surprise(&self, input: &[u8]) -> SurpriseReport {
        surprise(&self.store, input)
    }

    /// Распознавание токенов из сырых байт (read-only, без рождения новых).
    pub fn recognize(&self, input: &[u8]) -> Vec<TokenId> {
        StreamingRecognizer::recognize(&self.store, input)
    }
}

/// Порт приема внешних событий.
pub struct Port {
    snapshot: PortSnapshot,
    death_log: DeathLog,
    moderator: Moderator,
}

impl Port {
    pub fn new(snapshot: PortSnapshot, death_log: DeathLog, moderator: Moderator) -> Self {
        Self {
            snapshot,
            death_log,
            moderator,
        }
    }

    /// Открыть порт на сохранённой базе: стор и лог фокуса берутся из файла.
    pub fn open(path: &Path, moderator: Moderator) -> Result<Self, PortError> {
        let (snapshot, death_log) = PortSnapshot::open(path)?;
        Ok(Self::new(snapshot, death_log, moderator))
    }

    pub fn snapshot(&self) -> &PortSnapshot {
        &self.snapshot
    }

    pub fn death_log(&self) -> &DeathLog {
        &self.death_log
    }

    /// Приём внешнего байтового потока через Порт: распознавание через
    /// снапшот, Умеренность, фокус (`DeathLog::focus`).
    pub fn receive_and_focus(&mut self, input: &[u8], revolution: u64) -> Vec<TokenId> {
        let raw = self.snapshot.recognize(input);
        let moderated = self
            .moderator
            .moderate_with(&raw, self.snapshot.store(), self.snapshot.max_count());
        for &id in &moderated {
            self.death_log.focus(id, revolution);
        }
        moderated
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge::TieBreak;
    use crate::persist::save_all;
    use crate::wheel::WheelState;

    fn build_test_store() -> (Store, TokenId) {
        let mut store = Store::new();
        store.init_factory();
        let child1 = store.intern(0, &[b'a' as u32]);
        let child2 = store.intern(0, &[b'b' as u32]);
        let parent = store.intern(1, &[child1, child2]);
        (store, parent)
    }

    fn tmp_db(name: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("axmv2_port_{}_{}.redb", name, std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn test_port_snapshot_recognize() {
        let (store, _parent_id) = build_test_store();
        let snapshot = PortSnapshot::from_store(store);

        let tokens = snapshot.recognize(b"ab");
        assert!(!tokens.is_empty());
        assert_eq!(snapshot.store().bytes_of(tokens[0]), b"ab");
    }

    #[test]
    fn moderator_passes_factory_level_and_cuts_cold_and_saturated() {
        let mut store = Store::new();
        store.init_factory();
        let a = store.intern(0, &[b'a' as u32]);
        let b = store.intern(0, &[b'b' as u32]);
        let c = store.intern(0, &[b'c' as u32]);
        let cold = store.intern(1, &[a, b]); // count 0
        let mid = store.intern(1, &[b, c]);
        let hot = store.intern(1, &[a, c]);
        for _ in 0..40 {
            store.touch(hot);
        }
        for _ in 0..10 {
            store.touch(mid);
        }

        let moderator = Moderator::new(ModeratorConfig { min_count: 1, ..ModeratorConfig::default() });
        let out = moderator.moderate(&[a, cold, mid, hot], &store);
        // уровень 0 проходит; холодный (0 касаний) и перенасыщенный (максимум) отсечены
        assert_eq!(out, vec![a, mid]);
        // по умолчанию отсекается только перенасыщенный хвост
        assert_eq!(Moderator::default().moderate(&[a, cold, mid, hot], &store), vec![a, cold, mid]);

        let lax = Moderator::new(ModeratorConfig { min_count: 0, max_saturation_ratio: 2.0 });
        assert_eq!(lax.moderate(&[a, cold, mid, hot], &store), vec![a, cold, mid, hot]);
    }

    #[test]
    fn test_receive_and_focus_appends_to_death_log() {
        let (mut store, parent) = build_test_store();
        store.touch(parent);
        let c = store.intern(0, &[b'c' as u32]);
        let other = store.intern(1, &[parent, c]);
        for _ in 0..5 {
            store.touch(other);
        }
        let snapshot = PortSnapshot::from_store(store);
        let mut port = Port::new(snapshot, DeathLog::new(), Moderator::new(ModeratorConfig { min_count: 1, max_saturation_ratio: 2.0 }));

        let tokens = port.receive_and_focus(b"abc", 1);
        assert!(!tokens.is_empty());
        assert!(port.death_log().is_focused(tokens[0]));
    }

    #[test]
    fn open_reads_the_saved_file_and_matches_the_engine_recognizer() {
        let mut wheel = WheelState::new();
        let text = "привет мир. привет мир. привет, мир! привет мир. ".repeat(6);
        wheel.turn(text.as_bytes(), 2, TieBreak::BirthOrder);
        let mut log = DeathLog::new();
        log.mark(&wheel);
        let path = tmp_db("open");
        save_all(&mut wheel.store, &log, &path).unwrap();

        let (snapshot, loaded_log) = PortSnapshot::open(&path).unwrap();
        assert_eq!(snapshot.store().len(), wheel.store.len(), "стор прочитан из файла, а не пустой фабричный");
        assert_eq!(loaded_log.events().len(), log.events().len());
        assert!(snapshot.max_count() > 0, "счётчики приехали с диска");

        let from_port = snapshot.recognize("привет мир".as_bytes());
        let from_engine = StreamingRecognizer::recognize(&wheel.store, "привет мир".as_bytes());
        assert_eq!(from_port, from_engine);
        assert!(from_port.len() < "привет мир".len(), "известные составы должны сворачиваться");

        let missing = tmp_db("missing");
        assert!(PortSnapshot::open(&missing).is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn unknown_character_is_not_cut_in_half() {
        let (store, _) = build_test_store();
        let snapshot = PortSnapshot::from_store(store);
        let tokens = snapshot.recognize("я".as_bytes());
        let bytes: Vec<u8> = tokens.iter().flat_map(|&id| snapshot.store().bytes_of(id)).collect();
        assert_eq!(bytes, "я".as_bytes());
    }
}
