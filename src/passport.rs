//! Паспорта. Паспорт:
//! кто: читает паспорта из начала каждого модуля;
//! принимает: исходный текст модулей, вложенный при сборке;
//! отдаёт: паспорта списком, текстом и страницей `PASSPORTS.md`;
//! зовёт: -;
//! меняет: ничего;
//! не делает: не описывает модули сам: слова берёт из них;
//! при замене: новый модуль добавляется в `FILES`; проверка сверяет поле «зовёт» с кодом.

/// Все модули по порядку пути данных.
pub const FILES: [(&str, &str); 25] = [
    ("kinds", include_str!("kinds.rs")), ("seek_signs", include_str!("seek_signs.rs")), ("seek_borders", include_str!("seek_borders.rs")),
    ("seek_parts", include_str!("seek_parts.rs")), ("seek_repeats", include_str!("seek_repeats.rs")), ("seek_frames", include_str!("seek_frames.rs")), ("array", include_str!("array.rs")), ("store", include_str!("store.rs")),
    ("memory", include_str!("memory.rs")), ("assemble", include_str!("assemble.rs")), ("splice", include_str!("splice.rs")),
    ("frames", include_str!("frames.rs")), ("sense", include_str!("sense.rs")), ("focus", include_str!("focus.rs")),
    ("recall", include_str!("recall.rs")), ("sleep", include_str!("sleep.rs")), ("times", include_str!("times.rs")), ("disk", include_str!("disk.rs")), ("api", include_str!("api.rs")), ("terminal", include_str!("terminal.rs")), ("serve", include_str!("serve.rs")), ("mcp", include_str!("mcp.rs")), ("main", include_str!("main.rs")),
    ("passport", include_str!("passport.rs")), ("lib", include_str!("lib.rs")),
];
/// Поля паспорта. Обязательны все.
pub const FIELDS: [&str; 7] = ["кто", "принимает", "отдаёт", "зовёт", "меняет", "не делает", "при замене"];

pub struct Passport { pub module: &'static str, pub title: &'static str, pub fields: Vec<(&'static str, &'static str)>, pub notes: String }

pub fn all() -> Vec<Passport> { FILES.iter().map(|&(m, s)| parse(m, s)).collect() }

fn parse(module: &'static str, src: &'static str) -> Passport {
    let mut head = src.lines().map_while(|l| l.strip_prefix("//!")).map(str::trim);
    let title = head.next().unwrap_or("").trim_end_matches(" Паспорт:").trim_end_matches('.');
    let mut fields = vec![];
    let mut notes: Vec<&str> = vec![];
    let mut open = true;
    for l in head {
        if l.is_empty() { open = false }
        match l.split_once(": ").filter(|x| open && FIELDS.contains(&x.0)) {
            Some((k, v)) => fields.push((k, v.trim_end_matches([';', '.']))),
            None => notes.push(l),
        }
    }
    Passport { module, title, fields, notes: notes.join("\n").trim().into() }
}
impl Passport {
    pub fn get(&self, field: &str) -> &'static str { self.fields.iter().find(|f| f.0 == field).map_or("", |f| f.1) }
    pub fn calls(&self) -> Vec<&'static str> { self.get("зовёт").split(", ").filter(|x| !x.is_empty() && *x != "-").collect() }
}
/// Кто зовёт этот модуль: выводится из чужих паспортов, вручную не пишется.
pub fn called_by(module: &str, all: &[Passport]) -> Vec<&'static str> { all.iter().filter(|p| p.calls().contains(&module)).map(|p| p.module).collect() }

/// Паспорта в виде страницы: `PASSPORTS.md`.
pub fn page() -> String {
    let all = all();
    let mut o = String::from("# Паспорта модулей\n\nСоставлено из шапок `src/*.rs` командой `axmv2 passport`. Правится шапка модуля, а не эта страница.\n");
    for p in &all {
        o += &format!("\n## {} (`{}.rs`)\n\n", p.title, p.module);
        for (k, v) in &p.fields { o += &format!("- **{k}:** {}\n", if *v == "-" { "никого" } else { v }) }
        let by = called_by(p.module, &all);
        o += &format!("- **его зовут:** {}\n", if by.is_empty() { "никто из модулей".into() } else { by.join(", ") });
        if !p.notes.is_empty() { o += &format!("\n{}\n", p.notes) }
    }
    o
}
