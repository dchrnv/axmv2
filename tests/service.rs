//! Проверки службы: настоящие соединения, настоящая папка.
use axmv2::{disk::Disk, serve::{door, wrap, Client, Service}, Error};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("axmv2-service-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}
fn raw(at: SocketAddr, t: &[u8]) -> String {
    let mut c = TcpStream::connect(at).unwrap();
    c.write_all(t).unwrap();
    let mut o = vec![];
    let _ = c.read_to_end(&mut o);
    String::from_utf8_lossy(&o).into_owned()
}
fn get(at: SocketAddr, p: &str) -> String { raw(at, format!("GET {p} HTTP/1.1\r\nHost: {at}\r\n\r\n").as_bytes()) }
/// Поднять службу, спросить, остановить. Сама она здесь не учится: батарея.
fn with(dir: &PathBuf, f: impl FnOnce(SocketAddr, &Client)) { powered(dir, || false, f) }
fn powered(dir: &PathBuf, power: fn() -> bool, f: impl FnOnce(SocketAddr, &Client)) {
    let s = Service::new(Disk::open(dir).unwrap()).focus(std::time::Duration::from_millis(300)).power(power);
    let d = door(0).unwrap();
    let at = d.local_addr().unwrap();
    std::thread::scope(|sc| {
        let run = sc.spawn(|| s.run(d).unwrap());
        let c = (0..200).find_map(|_| Client::find(dir).or_else(|| { std::thread::sleep(std::time::Duration::from_millis(10)); None })).expect("служба поднялась");
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(at, &c)));
        c.ask("stop", &[]).unwrap();
        run.join().unwrap();
        if let Err(e) = r { std::panic::resume_unwind(e) }
    });
}
const TEXT: &str = "Старый мастер видел море. Молодой капитан видел берег. ";

#[test]
fn it_reads_answers_and_survives_restart() {
    let dir = folder("life");
    with(&dir, |at, c| {
        let name = wrap("моя книга.txt");
        let (code, b) = c.ask(&format!("read?name={name}"), TEXT.as_bytes()).unwrap();
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&b));
        let (_, b) = c.ask(&format!("read?name={name}"), TEXT.as_bytes()).unwrap();
        assert!(String::from_utf8_lossy(&b).contains("\"again\":true"));
        let a = get(at, &format!("/ask?q={}", wrap("капитан")));
        assert!(a.starts_with("HTTP/1.1 200") && a.contains("моя книга.txt"), "{a}");
        assert!(get(at, &format!("/thing?q={}", wrap("капитан"))).contains("\"t\":\"капитан\""));
        let (_, t) = c.ask("terminal", "ask\0капитан".as_bytes()).unwrap();
        assert!(String::from_utf8(t).unwrap().contains("капитан"));
        assert_eq!(c.ask("reread", &[]).unwrap().0, 200);
        // Пока служба держит папку, вторая программа её не откроет.
        assert!(matches!(Disk::open(&dir), Err(Error::Busy)));
    });
    assert!(!dir.join("service").exists() && Client::find(&dir).is_none());
    let d = Disk::open(&dir).unwrap();
    assert_eq!((d.replayed, d.mem.pieces.len()), (0, 1));
    assert_eq!(d.mem.piece_bytes(&d.mem.pieces[0]), TEXT.as_bytes());
}

#[test]
fn many_ask_while_one_writes() {
    let dir = folder("crowd");
    with(&dir, |at, c| {
        c.ask("read?name=a", TEXT.repeat(50).as_bytes()).unwrap();
        std::thread::scope(|s| {
            for _ in 0..8 { s.spawn(|| for _ in 0..25 { let a = get(at, &format!("/ask?q={}", wrap("мастер"))); assert!(a.starts_with("HTTP/1.1 200") && a.contains("мастер"), "{a}") }); }
            for i in 0..20 { let t = format!("{TEXT}{i} ").repeat(200); assert_eq!(c.ask(&format!("read?name=k{i}"), t.as_bytes()).unwrap().0, 200); }
        });
        assert!(get(at, "/").contains("\"pieces\":21"));
    });
}

#[test]
fn strangers_and_nonsense_are_refused() {
    let dir = folder("wall");
    with(&dir, |at, c| {
        c.ask("read?name=a", TEXT.as_bytes()).unwrap();
        let post = |p: &str, h: &str| raw(at, format!("POST {p} HTTP/1.1\r\n{h}Content-Length: 2\r\n\r\nab").as_bytes());
        let ours = format!("Host: {at}\r\n");
        assert!(post("/read?name=x", &format!("{ours}Origin: https://example.com\r\n")).starts_with("HTTP/1.1 403"));
        assert!(post("/read?name=x", &format!("{ours}Origin: null\r\n")).starts_with("HTTP/1.1 403"));
        assert!(post("/read?name=x", "Host: example.com\r\n").starts_with("HTTP/1.1 403"));
        assert!(post("/read?name=x", "Host: 127.0.0.1.example.com:80\r\n").starts_with("HTTP/1.1 403"));
        assert!(post("/read?name=x", "").starts_with("HTTP/1.1 400"));
        for p in ["/read?name=x", "/stop", "/reread", "/save"] { assert!(get(at, p).starts_with("HTTP/1.1 405"), "{p}") }
        // Стереть, подменить или вынести память целиком через службу нельзя.
        for p in ["/reset", "/load", "/нет"] { assert!(post(p, &ours).starts_with("HTTP/1.1 404"), "{p}") }
        assert!(post("/read", &ours).starts_with("HTTP/1.1 400"));
        assert!(post("/read?name=x&as=чушь", &ours).starts_with("HTTP/1.1 400"));
        assert!(raw(at, b"\r\n\r\n").starts_with("HTTP/1.1 400"));
        assert!(raw(at, format!("POST /read?name=x HTTP/1.1\r\n{ours}Content-Length: 99999999999\r\n\r\n").as_bytes()).starts_with("HTTP/1.1 413"));
        raw(at, &vec![b'x'; 40_000]);
        for p in ["/ask?q=%", "/ask?q=%ff%zz", "/ask", "/thing?q=4000000000", "/thing", "/made?q=%D1%8A%D1%8A", "/phrases?q=9", "/new?q=%00"] { assert!(get(at, p).starts_with("HTTP/1.1 200"), "{p}") }
        assert!(get(at, "/").contains("\"pieces\":1"));
    });
}

#[test]
fn a_dead_service_leaves_nothing_broken() {
    let dir = folder("dead");
    // Принято в журнал, снимка нет, адрес остался от упавшей службы.
    { let mut d = Disk::open(&dir).unwrap(); d.ingest("a", TEXT.as_bytes(), None).unwrap(); }
    std::fs::write(dir.join("service"), "127.0.0.1:9").unwrap();
    assert!(Client::find(&dir).is_none());
    with(&dir, |at, _| assert!(get(at, "/").contains("\"pieces\":1")));
    assert_eq!(Disk::open(&dir).unwrap().replayed, 0);
}

#[test]
fn it_sleeps_and_wakes_with_the_same_answers() {
    let dir = folder("sleep");
    with(&dir, |at, c| {
        c.ask("read?name=a", TEXT.repeat(300).as_bytes()).unwrap();
        let q = format!("/ask?q={}", wrap("мастер"));
        let was = get(at, &q);
        c.ask("save", &[]).unwrap();
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(700));
            assert_eq!(get(at, &q), was);
        }
        assert!(get(at, "/").contains("\"held\":0"));
        // Принятое сразу после сна не теряется.
        c.ask("read?name=b", format!("{TEXT} ещё раз").as_bytes()).unwrap();
    });
    assert_eq!(Disk::open(&dir).unwrap().mem.pieces.len(), 2);
}

#[test]
fn it_learns_and_keeps_a_goal() {
    let dir = folder("goal");
    let w = ["море", "волна", "парус", "берег", "ветер", "якорь", "огонь", "зола", "уголь", "пепел", "искра", "дым"];
    let mut x = 7u32;
    let text: String = (0..5000).map(|i| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; format!("{}{}", w[i / 100 % 2 * 6 + x as usize % 6], if i % 7 == 6 { ".\n" } else { " " }) }).collect();
    with(&dir, |at, c| {
        assert!(get(at, "/learn").starts_with("HTTP/1.1 405"));
        assert_eq!(c.ask("learn", &[]).unwrap().0, 400, "учиться не на чем");
        let text = format!("{text}огонь маяк скала.\n{text}");
        assert_eq!(c.ask("read?name=a", text.as_bytes()).unwrap().0, 200);
        let weigh = format!("/weigh?goal={}&v={}&v={}", wrap("море волна"), wrap("якорь"), wrap("пепел"));
        assert!(get(at, &weigh).contains("\"sense\":false"));
        let (code, b) = c.ask("learn", &[]).unwrap();
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&b));
        let first = get(at, &weigh);
        assert!(first.contains("\"sense\":true,\"stale\":false"), "{first}");
        let path = get(at, &format!("/path?from={}&goal={}", wrap("огонь"), wrap("маяк скала")));
        assert!(path.contains("\"piece\":\"a\""), "{path}");
        // Сон отпускает и чутьё; после него ответ тот же.
        std::thread::sleep(std::time::Duration::from_millis(900));
        assert_eq!(get(at, &weigh), first);
        assert!(get(at, "/pattern").contains("\"forms\":["));
        assert!(get(at, &format!("/pattern?q={}", wrap("у моря дом у моря сад"))).starts_with("HTTP/1.1 200"));
        assert!(get(at, "/path?from=x").starts_with("HTTP/1.1 400") && get(at, "/weigh?goal=x").starts_with("HTTP/1.1 400"));
    });
}

fn field(at: SocketAddr, name: &str) -> u64 {
    let s = get(at, "/state");
    s.split_once(&format!("\"{name}\":")).and_then(|x| x.1.split([',', '}']).next()).and_then(|x| x.parse().ok()).unwrap_or_else(|| panic!("{name}: {s}"))
}
fn until(at: SocketAddr, what: &str, f: impl Fn(&str) -> bool) -> String {
    for _ in 0..3000 { let s = get(at, "/state"); if f(&s) { return s } std::thread::sleep(std::time::Duration::from_millis(20)) }
    panic!("не дождались: {what}\n{}", get(at, "/state"))
}
/// Разные слова, чтобы нового хватило на усталость.
fn long(seed: u32) -> String {
    let mut x = seed;
    let mut r = move |n: usize| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as usize % n };
    let (a, b, c) = (["мор", "пар", "бер", "вет", "огн", "зол", "гор", "лес", "дом", "сад"], ["ник", "ов", "ист", "ан", "ин", "ок", "ух", "ел"], ["а", "ом", "у", "ы", "е", "ами", "ах", "ой"]);
    (0..6000).map(|i| format!("{}{}{}{}", a[r(10)], b[r(8)], c[r(8)], if i % 9 == 8 { ".\n" } else { " " })).collect()
}

#[test]
fn it_sleeps_when_tired_and_wakes_when_asked() {
    use axmv2::{sense, sleep, times::{Times, What}};
    let dir = folder("tired");
    let what = |d: &PathBuf| Times::new(d).all().unwrap().iter().filter_map(|t| t.what).collect::<Vec<_>>();
    // На батарее малой усталости мало: служба дремлет и не учится.
    with(&dir, |at, c| {
        assert_eq!(c.ask("read?name=a", long(1).as_bytes()).unwrap().0, 200);
        let f = field(at, "fatigue");
        assert!((sleep::TIRED..sleep::WORN).contains(&f), "{f}");
        until(at, "дрёма", |s| s.contains("\"now\":\"rests\""));
        // Вопрос о состоянии не будит.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let (_, t) = c.ask("terminal", b"state").unwrap();
        assert!(String::from_utf8(t).unwrap().starts_with("дремлет"));
        assert!(get(at, "/state").contains("\"now\":\"rests\"") && !dir.join(sense::FILE).exists());
        // Знакомое не утомляет.
        assert_eq!(c.ask("read?name=a", long(1).as_bytes()).unwrap().0, 200);
        assert_eq!(field(at, "fatigue"), f);
    });
    assert_eq!(what(&dir), [What::Read, What::Again]);
    // В сети засыпает и учится; вопрос будит, выключение откладывает недоспанное.
    powered(&dir, || true, |at, _| {
        until(at, "сон", |s| s.contains("\"now\":\"learns\""));
        let t = std::time::Instant::now();
        assert!(get(at, &format!("/ask?q={}", wrap("морника"))).starts_with("HTTP/1.1 200"));
        assert!(t.elapsed().as_millis() < 1000, "спящая отвечает сразу: {:?}", t.elapsed());
        until(at, "пробуждение", |s| s.contains("\"what\":\"woken\""));
    });
    assert!(dir.join(sleep::PART).exists() && !dir.join(sense::FILE).exists());
    // Досыпает после включения; принятое посреди сна достаётся следующему.
    powered(&dir, || true, |at, c| {
        until(at, "сон", |s| s.contains("\"now\":\"learns\""));
        assert_eq!(c.ask("read?name=b", long(77).as_bytes()).unwrap().0, 200);
        until(at, "два полных сна", |s| s.matches("\"what\":\"rested\"").count() == 2 && s.contains("\"now\":\"rests\""));
        assert_eq!(field(at, "fatigue"), 0);
    });
    assert!(!dir.join(sleep::PART).exists());
    let s = sense::Sense::load(&dir.join(sense::FILE)).unwrap().unwrap();
    assert_eq!((s.learned.len(), s.left), (2, 0));
}
