//! Проверки разговора с языковой моделью: настоящая программа, строки туда и обратно.
use axmv2::{disk::Disk, mcp::{answer, Json}};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("axmv2-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut m = Disk::open(&d).unwrap();
    m.ingest("Остров.txt", "Старый смотритель зажёг маяк. Капитан увидел «свет» и повернул к берегу. ".repeat(3).as_bytes(), None).unwrap();
    m.checkpoint().unwrap();
    d
}
fn text(j: &Json) -> String {
    let Some(Json::List(v)) = j.get("result").and_then(|r| r.get("content")) else { panic!("{j:?}") };
    v[0].get("text").and_then(Json::text).unwrap().into()
}

#[test]
fn a_whole_talk() {
    let dir = folder("talk");
    let mut p = Command::new(env!("CARGO_BIN_EXE_axmv2")).arg(&dir).arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let say = [
        r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":"два","method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"axiom_recall","arguments":{"query":"маяк"}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"axiom_books","arguments":{}}}"#,
    ];
    p.stdin.take().unwrap().write_all((say.join("\n") + "\n").as_bytes()).unwrap();
    let o = String::from_utf8(p.wait_with_output().unwrap().stdout).unwrap();
    let v: Vec<Json> = o.lines().map(|l| Json::read(l).expect(l)).collect();
    assert_eq!(v.len(), 4, "на уведомление не отвечают, лишних строк нет: {o}");
    assert_eq!(v[0].get("result").unwrap().get("protocolVersion").unwrap().text(), Some("2025-03-26"));
    assert_eq!(v[1].get("id").unwrap().text(), Some("два"));
    let Some(Json::List(t)) = v[1].get("result").unwrap().get("tools") else { panic!() };
    assert_eq!(t.len(), 3);
    assert!(text(&v[2]).contains("[1] Остров") && text(&v[2]).contains("зажёг маяк"));
    assert_eq!(text(&v[3]), "Остров");
}

#[test]
fn mistakes_are_answered() {
    let dir = folder("bad");
    let ask = |l: &str| Json::read(&answer(&dir, l).unwrap()).unwrap();
    let code = |j: &Json| j.get("error").and_then(|e| e.get("code")).cloned();
    assert_eq!(code(&ask("{это не json")), Some(Json::Raw("-32700".into())));
    assert_eq!(code(&ask(r#"{"id":1,"method":"resources/list"}"#)), Some(Json::Raw("-32601".into())));
    assert_eq!(code(&ask(r#"{"id":1,"method":"tools/call","params":{"name":"rm"}}"#)), Some(Json::Raw("-32602".into())));
    // Забытое поле: слова для модели, а не отказ.
    let j = ask(r#"{"id":1,"method":"tools/call","params":{"name":"axiom_path","arguments":{"from":"маяк"}}}"#);
    assert_eq!(j.get("result").unwrap().get("isError"), Some(&Json::Raw("true".into())));
    assert!(text(&j).contains("goal"));
    assert!(answer(&dir, r#"{"method":"notifications/cancelled"}"#).is_none());
    let j = ask(r#"{"id":1,"method":"tools/call","params":{"name":"axiom_recall","arguments":{"query":"\u043c\u0430\u044f\u043a \ud83d\ude00"}}}"#);
    assert!(text(&j).contains("маяк"));
    assert!(Json::read(&"[".repeat(100_000)).is_none() && Json::read("{\"a\":1}x").is_none() && Json::read("\"\\u12").is_none());
    assert_eq!(Json::read(r#""\ud83d\ude00\n\"""#).unwrap().text(), Some("😀\n\""));
}
