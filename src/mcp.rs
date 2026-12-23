//! Для языковой модели. Паспорт:
//! кто: даёт языковой модели обращаться к памяти как к инструменту, по протоколу MCP;
//! принимает: папку памяти и строки JSON-RPC, по одной на сообщение;
//! отдаёт: строки JSON-RPC с ответами памяти;
//! зовёт: api, disk, serve, terminal;
//! меняет: ничего: модель может только спрашивать;
//! не делает: не говорит с моделью первым и не решает, что ей спросить: это решает она сама;
//! при замене: проверка `tests/mcp.rs`; названия инструментов видит модель, менять их можно свободно.
//!
//! Программу запускает сама программа с моделью, например LM Studio, и держит
//! открытой. Работает служба: вопросы идут ей. Не работает: память открывается
//! на время вопроса, это десятая доля секунды.

use crate::{api, disk::Disk, serve::Client, terminal};
use std::io::{BufRead, Write};
use std::path::Path;

/// Версия протокола, если собеседник не назвал свою.
const PROTOCOL: &str = "2025-06-18";
/// Глубже этого вложенные записи не разбираются.
const DEEP: usize = 64;

/// Инструменты: имя, команда памяти, пояснение, поля вопроса.
type Tool = (&'static str, &'static str, &'static str, &'static [(&'static str, &'static str)]);
const TOOLS: [Tool; 3] = [
    ("axiom_recall", "recall", "Найти в прочитанных книгах отрывки по теме. Отдаёт до пяти дословных отрывков с названием книги. Зови перед ответом на любой вопрос о содержании книг, о людях, символах и понятиях. Можно звать несколько раз с разными словами.",
        &[("query", "О чём нужны отрывки: несколько главных слов темы, на языке книг, обычно по-русски")]),
    ("axiom_path", "path", "Найти, как в книгах связаны две темы: цепочки дословных отрывков, которые ведут от первой ко второй, часто через разные книги.",
        &[("from", "Одно слово, с которого начать"), ("goal", "Тема, к которой прийти: одно или несколько слов")]),
    ("axiom_books", "books", "Список всего, что прочитано.", &[]),
];
const ABOUT: &str = "Аксиом помнит прочитанные книги дословно. Отвечая по книгам, сначала найди отрывки инструментом axiom_recall, опирайся на них и называй книгу.";

/// Запись JSON. Числа и слова `true`, `false`, `null` хранятся как написаны.
#[derive(Debug, Clone, PartialEq)]
pub enum Json { Raw(String), Text(String), List(Vec<Json>), Map(Vec<(String, Json)>) }
impl Json {
    pub fn read(s: &str) -> Option<Json> {
        let mut r = Reader { s: s.as_bytes(), i: 0 };
        let v = r.value(0)?;
        r.space();
        (r.i == r.s.len()).then_some(v)
    }
    pub fn get(&self, k: &str) -> Option<&Json> { match self { Json::Map(v) => v.iter().find(|x| x.0 == k).map(|x| &x.1), _ => None } }
    pub fn text(&self) -> Option<&str> { match self { Json::Text(t) => Some(t), _ => None } }
    fn write(&self) -> String {
        match self {
            Json::Raw(t) => t.clone(),
            Json::Text(t) => api::text(t),
            Json::List(v) => format!("[{}]", v.iter().map(Json::write).collect::<Vec<_>>().join(",")),
            Json::Map(v) => format!("{{{}}}", v.iter().map(|(k, x)| format!("{}:{}", api::text(k), x.write())).collect::<Vec<_>>().join(",")),
        }
    }
}
struct Reader<'a> { s: &'a [u8], i: usize }
impl Reader<'_> {
    fn space(&mut self) { while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) { self.i += 1 } }
    fn eat(&mut self, c: u8) -> bool { self.space(); let y = self.s.get(self.i) == Some(&c); self.i += y as usize; y }
    fn value(&mut self, deep: usize) -> Option<Json> {
        if deep > DEEP { return None }
        self.space();
        match *self.s.get(self.i)? {
            b'"' => self.string().map(Json::Text),
            b'[' => {
                self.i += 1;
                let mut v = vec![];
                if self.eat(b']') { return Some(Json::List(v)) }
                loop { v.push(self.value(deep + 1)?); if self.eat(b']') { return Some(Json::List(v)) } if !self.eat(b',') { return None } }
            }
            b'{' => {
                self.i += 1;
                let mut v = vec![];
                if self.eat(b'}') { return Some(Json::Map(v)) }
                loop {
                    self.space();
                    let k = self.string()?;
                    if !self.eat(b':') { return None }
                    v.push((k, self.value(deep + 1)?));
                    if self.eat(b'}') { return Some(Json::Map(v)) }
                    if !self.eat(b',') { return None }
                }
            }
            _ => {
                let a = self.i;
                while self.s.get(self.i).is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)) { self.i += 1 }
                let t = std::str::from_utf8(&self.s[a..self.i]).ok()?;
                (matches!(t, "true" | "false" | "null") || t.starts_with(|c: char| c == '-' || c.is_ascii_digit()) && t.parse::<f64>().is_ok()).then(|| Json::Raw(t.into()))
            }
        }
    }
    fn hex(&mut self) -> Option<u32> { let h = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?; self.i += 4; u32::from_str_radix(h, 16).ok() }
    fn string(&mut self) -> Option<String> {
        if self.s.get(self.i) != Some(&b'"') { return None }
        self.i += 1;
        let mut o = vec![];
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(o).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n', b't' => '\t', b'r' => '\r', b'b' => '\u{8}', b'f' => '\u{c}', b'"' | b'\\' | b'/' => e as char,
                        b'u' => {
                            let a = self.hex()?;
                            // Знак за пределами шестнадцати бит записан двумя половинами.
                            if (0xD800..0xDC00).contains(&a) && self.s.get(self.i..self.i + 2) == Some(b"\\u") {
                                self.i += 2;
                                let b = self.hex()?;
                                char::from_u32(0x10000 + ((a - 0xD800) << 10) + b.wrapping_sub(0xDC00) % 0x400).unwrap_or('\u{fffd}')
                            } else { char::from_u32(a).unwrap_or('\u{fffd}') }
                        }
                        _ => return None,
                    };
                    o.extend(ch.encode_utf8(&mut [0; 4]).bytes());
                }
                c => o.push(c),
            }
        }
    }
}

/// Спросить память: у службы, если она работает, иначе открыв папку самим.
fn ask(dir: &Path, cmd: &str, a: &[String]) -> Result<String, String> {
    if let Some(s) = Client::find(dir) {
        let body = std::iter::once(cmd).chain(a.iter().map(|x| x.as_str())).collect::<Vec<_>>().join("\0");
        return match s.ask("terminal", body.as_bytes()) {
            Ok((200, b)) => Ok(String::from_utf8_lossy(&b).into_owned()),
            Ok((404, _)) => Err("служба памяти запущена из старой версии: её нужно остановить и запустить снова".into()),
            Ok((_, b)) => Err(String::from_utf8_lossy(&b).into_owned()),
            Err(e) => Err(format!("служба памяти не ответила: {e}")),
        };
    }
    let d = Disk::open(dir).map_err(|e| e.to_string())?;
    terminal::answer(&d.mem, cmd, a).or_else(|| terminal::toward(&d.mem, None, cmd, a)).ok_or_else(|| "нет такой команды".into())
}

fn tools() -> String {
    let one = |t: &Tool| {
        let props = t.3.iter().map(|(n, d)| format!("{}:{{\"type\":\"string\",\"description\":{}}}", api::text(n), api::text(d))).collect::<Vec<_>>().join(",");
        let need = t.3.iter().map(|x| api::text(x.0)).collect::<Vec<_>>().join(",");
        format!("{{\"name\":{},\"description\":{},\"inputSchema\":{{\"type\":\"object\",\"properties\":{{{props}}},\"required\":[{need}]}},\"annotations\":{{\"readOnlyHint\":true,\"openWorldHint\":false}}}}", api::text(t.0), api::text(t.2))
    };
    format!("{{\"tools\":[{}]}}", TOOLS.iter().map(one).collect::<Vec<_>>().join(","))
}
fn call(dir: &Path, p: Option<&Json>) -> Result<String, (i32, String)> {
    let name = p.and_then(|p| p.get("name")).and_then(Json::text).unwrap_or("");
    let Some(t) = TOOLS.iter().find(|t| t.0 == name) else { return Err((-32602, format!("нет инструмента {name}"))) };
    // Модель может прислать число вместо слова или забыть поле: ей отвечают
    // словами, чтобы она поправилась сама.
    let field = |k: &str| match p.and_then(|p| p.get("arguments")).and_then(|a| a.get(k)) { Some(Json::Text(s)) => s.trim().replace('\0', " "), Some(Json::Raw(s)) if s != "null" => s.clone(), _ => String::new() };
    let a: Vec<String> = t.3.iter().map(|f| field(f.0)).collect();
    let r = match t.3.iter().zip(&a).find(|x| x.1.is_empty()) { Some((f, _)) => Err(format!("не заполнено поле {}: {}", f.0, f.1)), None => ask(dir, t.1, &a) };
    let (bad, s) = match r { Ok(s) => (false, s), Err(s) => (true, s) };
    Ok(format!("{{\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"isError\":{bad}}}", api::text(s.trim())))
}

/// Ответ на одну строку. Пусто, если отвечать не нужно.
pub fn answer(dir: &Path, line: &str) -> Option<String> {
    let fail = |id: &str, code: i32, t: &str| Some(format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"error\":{{\"code\":{code},\"message\":{}}}}}", api::text(t)));
    let Some(j) = Json::read(line) else { return fail("null", -32700, "это не JSON") };
    if let Json::List(v) = &j {
        let v: Vec<String> = v.iter().filter_map(|x| answer(dir, &x.write())).collect();
        return (!v.is_empty()).then(|| format!("[{}]", v.join(",")));
    }
    let id = j.get("id")?.write();
    let Some(method) = j.get("method").and_then(Json::text) else { return fail(&id, -32600, "нет поля method") };
    let p = j.get("params");
    let r = match method {
        "initialize" => {
            let v = p.and_then(|p| p.get("protocolVersion")).and_then(Json::text).unwrap_or(PROTOCOL);
            Ok(format!("{{\"protocolVersion\":{},\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"axiom\",\"version\":{}}},\"instructions\":{}}}", api::text(v), api::text(env!("CARGO_PKG_VERSION")), api::text(ABOUT)))
        }
        "ping" => Ok("{}".into()),
        "tools/list" => Ok(tools()),
        "tools/call" => call(dir, p),
        _ => Err((-32601, format!("не знаю метода {method}"))),
    };
    match r { Ok(r) => Some(format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{r}}}")), Err((c, t)) => fail(&id, c, &t) }
}

/// Отвечать, пока собеседник не закроет разговор.
pub fn run(dir: &Path) -> std::io::Result<()> {
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() { continue }
        if let Some(r) = answer(dir, &line) { writeln!(out, "{r}")?; out.flush()? }
    }
    Ok(())
}
