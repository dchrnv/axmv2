//! Фокус. Паспорт:
//! кто: держит цель и ведёт к ней по прочитанному, шаг за шагом;
//! принимает: цель и начало словами; память; для суда над вариантами чутьё, если оно училось;
//! отдаёт: что из предложенного ближе к цели; пути из настоящих отрывков с местами и близостью их конца к цели;
//! зовёт: kinds, memory, sense, store;
//! меняет: ничего;
//! не делает: цель не ставит и не меняет; в память не пишет; связность отрывков по смыслу не проверяет;
//! при замене: проверка `--example goal`: с целью путь обязан приходить к ней чаще, чем с чужой целью.
//!
//! Шаг: из слов, на которых путь стоит, видны все места, где они ещё
//! встречались. Для каждого берётся окно вперёд и сравнивается с целью. Вниз
//! окно раскрывается, когда слово редкое: берутся и места его родни (падежи,
//! другие формы). Лучшие пути остаются, прочие отбрасываются. Если шаги
//! перестали приближать, ход закончен.
//!
//! Дорогу выбирают общие слова: лучшее место берётся из тысяч, и там точное
//! слово надёжнее чутья. Близость конца пути показывает, сколько от слов цели
//! сошлось в одном окне; у цели из нескольких слов она высока и без смысла. Чутьё судит, когда вариантов немного (`weigh`).

use crate::kinds;
use crate::memory::{Memory, Piece};
use crate::sense::{plain, words_of, Print, Sense};
use crate::store::Id;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Окно вперёд, в словах.
pub const AHEAD: usize = 25;
/// На столько слов путь продвигается за шаг, если никуда не переходит.
const STRIDE: usize = 12;
/// Пути, которые стоят ближе друг к другу, считаются одним, в местах ряда.
const APART: usize = 200;
/// Сколько путей держать.
const PATHS: usize = 4;
const STEPS: usize = 8;
/// Столько шагов без приближения, и ход закончен.
const PATIENCE: usize = 2;
/// Сколько мест слова просматривать.
const PLACES: usize = 48;
/// Слово, по которому стоит переходить: частое ни о чём не говорит. В малой
/// памяти редких слов нет, и порогом служит половина возможного.
const TELLING: f32 = 5.0;
/// Слово с таким числом мест дополняется роднёй.
const FEW: usize = 5;
const KIN: usize = 6;
/// Переход обязан дать хотя бы столько.
const JUMP: f32 = 0.3;
/// Вес чутья рядом с общими словами.
const TRUST: f32 = 0.5;
/// Со сколькими случайными местами сравнивать.
const CROWD: usize = 300;

type Trait = (u64, f32, u32);

pub struct Focus<'a> {
    m: &'a Memory,
    sense: Option<&'a Sense>,
    aim: Vec<Id>,
    goal: HashMap<u64, f32>,
    print: Print,
    trust: f32,
    /// Сколько отрывков по 60 слов в связной речи: мера редкости.
    blocks: f32,
    /// Участок ряда, который не показывать: для проверок.
    pub shun: Option<(u32, u32)>,
    known: RefCell<HashMap<Id, Rc<[Trait]>>>,
}
/// Участки ряда по порядку. `reach`: близость последнего окна к цели, единица это сама цель.
#[derive(Clone, Debug)]
pub struct Path { pub parts: Vec<(u32, u32)>, pub reach: f32 }
#[derive(Clone)]
struct Walker { parts: Vec<(u32, u32)>, at: usize, score: f32 }

impl<'a> Focus<'a> {
    /// Пусто, если в цели нет ни одного слова, о котором память что-то знает.
    pub fn new(m: &'a Memory, sense: Option<&'a Sense>, goal: &str) -> Option<Focus<'a>> { Self::of(m, sense, &words_of(m, &m.read(goal.as_bytes()))) }
    pub fn of(m: &'a Memory, sense: Option<&'a Sense>, goal: &[Id]) -> Option<Focus<'a>> {
        let mut f = Focus { m, sense: sense.filter(|s| !s.is_empty()), aim: goal.to_vec(), goal: HashMap::new(), print: Print::default(), trust: 0.0, blocks: 1.0, shun: None, known: RefCell::default() };
        // В речи слово и промежуток чередуются: слов вдвое меньше, чем мест.
        f.blocks += m.pieces.iter().filter(|p| speech(m, p)).map(|p| p.end - p.start).sum::<u32>() as f32 / 120.0;
        let t = f.traits(goal);
        if t.iter().all(|t| t.1 <= 0.0) { return None }
        if let Some(s) = f.sense {
            let mine = |w: &&Id| f.of_word(**w).iter().any(|t| t.2 != u32::MAX);
            // О цели из непрочитанного чутьё судить не может.
            f.trust = TRUST * goal.iter().filter(mine).count() as f32 / goal.len() as f32;
            f.print = s.print(&rows(&t));
        }
        f.goal = t.iter().map(|t| (t.0, t.1 * t.1)).collect();
        Some(f)
    }

    fn of_word(&self, w: Id) -> Rc<[Trait]> {
        if let Some(t) = self.known.borrow().get(&w) { return t.clone() }
        // Редкость слова, о котором чутьё не знает: по счёту в памяти.
        // Заглавная запись частого слова редкой не считается.
        let rare = |id: Id| (self.blocks / (self.m.count[id as usize].max(self.m.count[plain(self.m, id).0 as usize]) as f32 + 0.5)).ln().max(0.0);
        let t: Rc<[Trait]> = crate::sense::traits(self.m, w).into_iter().enumerate().filter_map(|(i, k)| match self.sense.and_then(|s| s.row(k).map(|r| (s, r))) {
            Some((s, r)) => Some((k, s.rare(r), r)),
            None if i == 0 => Some((k, rare(w), u32::MAX)),
            None => None,
        }).collect();
        self.known.borrow_mut().insert(w, t.clone());
        t
    }
    fn traits(&self, words: &[Id]) -> Vec<Trait> {
        let mut t: Vec<Trait> = words.iter().flat_map(|&w| self.of_word(w).to_vec()).collect();
        t.sort_unstable_by_key(|t| t.0);
        t.dedup_by_key(|t| t.0);
        t
    }
    /// Насколько отрывок близок к цели: общие слова и чутьё вместе.
    pub fn score(&self, words: &[Id]) -> f32 {
        let t = self.traits(words);
        let felt = match self.sense { Some(s) if self.trust > 0.0 => self.trust * Sense::close(&self.print, &s.print(&rows(&t))), _ => 0.0 };
        self.common(&t) + felt
    }
    /// Только общие слова и части слов: ими выбирается дорога.
    fn common(&self, t: &[Trait]) -> f32 { (1.0 + t.iter().filter_map(|t| self.goal.get(&t.0)).sum::<f32>()).ln() }

    // ---------- по ряду ----------

    /// Места ближайших слов после `p`, не дальше своего куска.
    fn after(&self, p: usize, n: usize) -> Vec<usize> {
        let k = &self.m.pieces[self.m.piece_at(p as u32)];
        let edges = &self.m.rules[k.rule as usize].edges;
        (p + 1..k.end as usize).take(n * 6).filter(|&i| self.m.is_word_in(self.m.row[i], edges)).take(n).collect()
    }
    /// Близость окна, которое открывается за местом `p`.
    pub fn window(&self, p: usize, n: usize) -> f32 { self.score(&self.words_after(p, n)) }
    fn words_after(&self, p: usize, n: usize) -> Vec<Id> { self.after(p, n).iter().map(|&i| self.m.row[i]).collect() }
    fn road(&self, p: usize) -> f32 { self.common(&self.traits(&self.words_after(p, AHEAD))) }
    fn hidden(&self, p: usize) -> bool { self.shun.is_some_and(|(a, b)| (a as usize..b as usize).contains(&p)) }
    /// Места слова, при нехватке и его родни, равномерно.
    fn places(&self, w: Id) -> Vec<usize> {
        let mut v = self.spread(w);
        if v.len() < FEW { for k in self.m.kin(w).into_iter().take(KIN) { v.extend(self.spread(k)) } }
        v.retain(|&p| !self.hidden(p) && speech(self.m, &self.m.pieces[self.m.piece_at(p as u32)]));
        v
    }
    fn spread(&self, w: Id) -> Vec<usize> {
        let all: Vec<u32> = self.m.at(w).take(100_000).collect();
        let step = (all.len() as f64 / PLACES as f64).max(1.0);
        (0..all.len().min(PLACES)).map(|i| all[(i as f64 * step) as usize] as usize).collect()
    }

    /// Близость случайных мест памяти при таком окне, по возрастанию.
    fn crowd(&self, n: usize) -> Vec<f32> {
        let ps: Vec<_> = self.m.pieces.iter().filter(|p| p.end > p.start && speech(self.m, p) && self.sense.is_none_or(|s| s.learned.contains(&p.hash))).collect();
        let all: u64 = ps.iter().map(|p| (p.end - p.start) as u64).sum();
        if all == 0 { return vec![] }
        let mut v: Vec<f32> = (0..CROWD as u64).map(|i| {
            // Равномерный обход без случайности: ответ всегда один и тот же.
            let mut x = (i * 2 + 1) * all / (CROWD as u64 * 2);
            let p = ps.iter().find(|p| { let l = (p.end - p.start) as u64; if x < l { true } else { x -= l; false } }).unwrap();
            self.window(p.start as usize + x as usize, n)
        }).collect();
        v.sort_by(f32::total_cmp);
        v
    }

    // ---------- вопросы ----------

    /// Близость каждого варианта к цели и доля случайных отрывков той же
    /// длины, которые от цели дальше.
    pub fn weigh(&self, variants: &[&str]) -> Vec<(f32, f64)> {
        variants.iter().map(|v| {
            let w = words_of(self.m, &self.m.read(v.as_bytes()));
            if w.is_empty() { return (0.0, 0.0) }
            let s = self.score(&w);
            (s, share(&self.crowd(w.len().min(AHEAD * 2)), s))
        }).collect()
    }

    /// Пути от начала к цели, лучший первым.
    pub fn paths(&self, from: &str) -> Vec<Path> {
        let m = self.m;
        let units = m.read(from.as_bytes());
        let words = words_of(m, &units);
        let mut start: Vec<usize> = m.ask(from, 8).1.iter().map(|p| p.at as usize).collect();
        let mut by = words.clone();
        by.sort_by_key(|&w| m.count[w as usize]);
        for &w in by.iter().take(4) { start.extend(self.places(w)) }
        self.paths_at(&start)
    }
    /// То же, но начало это места ряда.
    pub fn paths_at(&self, start: &[usize]) -> Vec<Path> {
        let telling = TELLING.min((self.blocks / 1.5).ln() / 2.0);
        let mut now: Vec<Walker> = start.iter().filter(|&&p| !self.hidden(p) && speech(self.m, &self.m.pieces[self.m.piece_at(p as u32)])).map(|&p| Walker { parts: vec![], at: p, score: self.road(p) }).collect();
        self.keep(&mut now);
        let mut best = now.clone();
        let mut idle = 0;
        for _ in 0..STEPS {
            let top = best.first().map_or(f32::MIN, |b| b.score);
            let mut next: Vec<Walker> = vec![];
            for w in &now {
                let road = self.after(w.at, STRIDE);
                if let Some(&p) = road.last().filter(|_| road.len() == STRIDE) {
                    if !self.hidden(p) { next.push(Walker { parts: join(&w.parts, (w.at, p)), at: p, score: self.road(p) }) }
                }
                for &q in [w.at].iter().chain(&road) {
                    if self.of_word(self.m.row[q]).first().is_none_or(|t| t.1 < telling) { continue }
                    for p in self.places(self.m.row[q]) {
                        if p.abs_diff(w.at) < AHEAD * 2 || w.parts.iter().any(|&(a, b)| (a as usize..=b as usize + AHEAD).contains(&p)) { continue }
                        let s = self.road(p);
                        if s > w.score + JUMP { next.push(Walker { parts: join(&w.parts, (w.at, q)), at: p, score: s }) }
                    }
                }
            }
            self.keep(&mut next);
            if next.is_empty() { break }
            now = next;
            best.extend(now.iter().cloned());
            self.keep(&mut best);
            if best[0].score > top + 1e-3 { idle = 0 } else { idle += 1; if idle == PATIENCE { break } }
        }
        let whole = self.common(&self.traits(&self.aim));
        best.into_iter().filter(|w| w.score > 0.0).map(|w| {
            let end = self.after(w.at, AHEAD).last().copied().unwrap_or(w.at);
            Path { parts: join(&w.parts, (w.at, end)), reach: w.score / whole }
        }).collect()
    }
    /// Оставить лучшие пути, которые стоят в разных местах.
    fn keep(&self, v: &mut Vec<Walker>) {
        v.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.parts.len().cmp(&b.parts.len())).then(a.at.cmp(&b.at)));
        let mut had: Vec<usize> = vec![];
        let mut same = HashSet::new();
        v.retain(|w| had.len() < PATHS && same.insert(w.at) && had.iter().all(|h| h.abs_diff(w.at) > APART) && { had.push(w.at); true });
    }
}
/// Связный текст: по списку слов или по коду путь не ведёт.
fn speech(m: &Memory, p: &Piece) -> bool { matches!(m.rules[p.rule as usize].kind, kinds::SELF | kinds::DENSE) }
fn rows(t: &[Trait]) -> Vec<u32> { t.iter().map(|t| t.2).filter(|&r| r != u32::MAX).collect() }
fn share(sorted: &[f32], s: f32) -> f64 { if sorted.is_empty() { 0.0 } else { sorted.partition_point(|&x| x < s) as f64 / sorted.len() as f64 } }
/// Добавить участок; если он продолжает прежний, они сливаются.
fn join(parts: &[(u32, u32)], (a, b): (usize, usize)) -> Vec<(u32, u32)> {
    let mut v = parts.to_vec();
    match v.last_mut() { Some(l) if l.1 as usize == a => l.1 = b as u32, _ => v.push((a as u32, b as u32)) }
    v
}
