//! Инварианты: то, что должно держаться при любых данных.
use axmv2::{disk::{Disk, Shared}, store::*, Error, Memory};
use std::io::Write;

fn noise(n: usize, mut x: u32) -> Vec<u8> { (0..n).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect() }
fn verse(k: usize) -> String {
    let w = ["ветер", "вода", "камень", "огонь", "дорога", "Ветер", "Вода", "ветром", "водой", "камнем"];
    (0..k).map(|i| format!("{} {} {}{}", w[i * 7 % 10], w[(i * i + 3) % 10], w[(i * 3 + i / 5) % 10], if i % 4 == 3 { ".\n" } else { ", " })).collect()
}
fn dir(n: &str) -> std::path::PathBuf { let d = std::env::temp_dir().join(format!("axmv2-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); d }

#[test]
fn everything_comes_back_byte_for_byte() {
    let mut m = Memory::new();
    let mut cut = "пёс".as_bytes().to_vec();
    cut.pop();
    let all = [verse(400).into_bytes(), noise(20_000, 7), cut, vec![0; 999], b"x".to_vec(), "漢字も読む🙂🙂 漢字も".into(), [verse(50).into_bytes(), noise(300, 3)].concat()];
    for (i, a) in all.iter().enumerate() { m.ingest(&i.to_string(), a).unwrap(); }
    for (p, a) in m.pieces.iter().zip(&all) { assert_eq!(&m.piece_bytes(p), a, "{}", p.name) }
}
#[test]
fn one_content_one_thing() {
    let mut s = Store::new();
    let ab = s.intern(&[97, 98], PART).0;
    let bc = s.intern(&[98, 99], PART).0;
    let x = s.intern(&[ab, 99], WORD).0;
    assert_eq!(s.intern(&[97, bc], WORD), (x, false));
    assert_eq!(s.intern(&[97, 98, 99], PHRASE), (x, false));
    let mut m = Memory::new();
    m.ingest("a", verse(300).as_bytes()).unwrap();
    m.ingest("b", &noise(5000, 9)).unwrap();
    let mut seen = std::collections::HashSet::new();
    for id in 0..m.store.len() as Id { assert!(seen.insert(m.store.bytes(id))) }
}
#[test]
fn known_text_gives_no_births() {
    let mut m = Memory::new();
    m.ingest("a", verse(500).as_bytes()).unwrap();
    let n = m.store.len();
    let r = m.ingest("b", verse(500).as_bytes()).unwrap();
    assert!(r.again && m.store.len() == n && m.pieces[0].seen == 2);
}
#[test]
fn old_bodies_never_change() {
    let mut m = Memory::new();
    m.ingest("a", verse(300).as_bytes()).unwrap();
    let old: Vec<Vec<Id>> = (0..m.store.len() as Id).map(|i| m.store.body(i).to_vec()).collect();
    m.ingest("b", (verse(700) + "новые слова тоже").as_bytes()).unwrap();
    for (i, b) in old.iter().enumerate() { assert_eq!(m.store.body(i as Id), &b[..]) }
}
#[test]
fn links_go_down_and_up() {
    let mut m = Memory::new();
    m.ingest("a", verse(300).as_bytes()).unwrap();
    for id in 256..m.store.len() as Id { for &c in m.store.body(id) { assert!(c < id && m.store.up(c).any(|p| p == id)) } }
}
#[test]
fn snapshot_returns_the_same_answers() {
    let mut m = Memory::new();
    m.ingest("a", verse(600).as_bytes()).unwrap();
    let k = Memory::load(&m.save()).unwrap();
    assert_eq!(k.save(), m.save());
    let see = |m: &Memory| { let (t, p, n) = m.ask("ветер камень", 5); (format!("{t:?}"), p.iter().map(|x| x.at).collect::<Vec<_>>(), format!("{n:?}")) };
    assert_eq!(see(&k), see(&m));
}
#[test]
fn broken_files_are_refused_not_trusted() {
    let mut m = Memory::new();
    m.ingest("a", verse(60).as_bytes()).unwrap();
    let f = m.save();
    for i in (0..f.len()).step_by(37) { let mut g = f.clone(); g[i] ^= 0x55; if let Ok(k) = Memory::load(&g) { assert_eq!(k.save(), f) } }
    for i in (0..f.len()).step_by(101) { assert!(Memory::load(&f[..i]).is_err()) }
}
#[test]
fn torn_journal_loses_only_the_tail() {
    let d = dir("torn");
    { let mut k = Disk::open(&d).unwrap(); k.ingest("a", verse(100).as_bytes(), None).unwrap(); k.checkpoint().unwrap();
      k.ingest("b", verse(150).as_bytes(), None).unwrap(); k.ingest("c", b"ccc", None).unwrap(); }
    let j = d.join("journal.ax");
    let n = std::fs::metadata(&j).unwrap().len();
    std::fs::OpenOptions::new().write(true).open(&j).unwrap().set_len(n - 2).unwrap();
    { let mut k = Disk::open(&d).unwrap(); assert_eq!(k.mem.pieces.len(), 2); k.ingest("d", b"ddd", None).unwrap(); }
    std::fs::OpenOptions::new().append(true).open(&j).unwrap().write_all(b"junk").unwrap();
    let k = Disk::open(&d).unwrap();
    assert_eq!(k.mem.pieces.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), ["a", "b", "d"]);
    let _ = std::fs::remove_dir_all(&d);
}
#[test]
fn limit_refuses_before_writing() {
    let mut m = Memory::new();
    m.ingest("a", verse(100).as_bytes()).unwrap();
    let was = m.save();
    m.limit = m.ram() + 10;
    assert!(matches!(m.ingest("b", verse(200).as_bytes()), Err(Error::Full { .. })));
    assert_eq!(m.save(), was);
}
#[test]
fn readers_work_while_the_writer_learns() {
    let mut m = Memory::new();
    m.ingest("a", verse(300).as_bytes()).unwrap();
    let s = Shared::new(m);
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|t| {
        for _ in 0..3 { t.spawn(|| while !stop.load(std::sync::atomic::Ordering::Relaxed) { let m = s.read(); assert!(!m.ask("ветер", 3).1.is_empty()) }); }
        for i in 0..8 { s.ingest("n", (verse(100 + i) + "x").as_bytes()).unwrap(); }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    assert_eq!(s.read().pieces.len(), 9);
}
#[test]
fn same_input_same_memory() {
    let go = || { let mut m = Memory::new(); for k in [400, 90, 700] { m.ingest("t", (verse(k) + &k.to_string()).as_bytes()).unwrap(); } m.save() };
    assert_eq!(go(), go());
}

fn chess(n: usize) -> String {
    let m = ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O", "Be7"];
    (0..n).map(|g| format!("[Event \"T{}\"]\n[White \"A,B\"]\n\n", g % 9) + &(0..5).map(|i| format!("{}.{} {} ", i + 1, m[i * 2], m[(i * 2 + 1 + g % 2 * 2) % 10])).collect::<String>() + "1-0\n\n").collect()
}
#[test]
fn kinds_are_recognised_and_can_be_overruled() {
    use axmv2::kinds::*;
    assert_eq!(detect(chess(5).as_bytes()), GAMES);
    assert_eq!(detect(b"(;GM[1]SZ[19];B[pd];W[qp];B[dd];W[cn];B[dq];W[cq];B[cp];W[dp])"), GAMES);
    assert_eq!(detect(verse(200).as_bytes()), SELF);
    assert_eq!(detect("玄德曰此人何也曹操大怒引兵而去玄德曰今日之事如何關公曰願往玄德大喜曹操引兵追之不及而還玄德大喜".as_bytes()), DENSE);
    assert_eq!(detect(&noise(5000, 5)), SELF);
    let mut m = Memory::new();
    let r = m.ingest_as("x", chess(30).as_bytes(), Some(SELF)).unwrap();
    assert_eq!(m.rules[m.pieces[r.piece].rule as usize].kind, SELF);
}
#[test]
fn moves_become_words_and_carry_the_hint_mark() {
    let mut m = Memory::new();
    m.ingest("игры", chess(60).as_bytes()).unwrap();
    let u = m.read(b"2.Nf3 Nc6");
    let w: Vec<Id> = u.iter().filter(|u| !u.edge).map(|u| u.id.expect("ход известен")).collect();
    assert!(w.iter().any(|&i| m.store.text(i) == "Nf3" && m.store.on(i, HINT)));
    assert_eq!(m.piece_bytes(&m.pieces[0]), chess(60).as_bytes());
}
#[test]
fn a_new_language_is_learned_in_a_full_memory() {
    let stems = ["камен", "дорог", "вечер", "голос", "корабл", "зерка", "облак", "молни"];
    let ends = ["ами", "ого", "ный", "ость", "ение", "ях", "у", "ами"];
    let new: String = (0..900).map(|i| format!("{}{} ", stems[i * 5 % 8], ends[i / 8 % 8])).collect();
    let mut x = 1u32;
    let past: String = (0..60_000).map(|_| { x = x.wrapping_mul(1103515245).wrapping_add(12345); let k = x >> 8; format!("{}{}{} ", ["tra", "lom", "ker", "dis", "vul"][k as usize % 5], ["ne", "po", "xi", "gat"][(k >> 4) as usize % 4], k % 997) }).collect();
    let mut m = Memory::new();
    m.ingest("прошлое", past.as_bytes()).unwrap();
    m.ingest("новое", new.as_bytes()).unwrap();
    let id = m.read("дорогость".as_bytes()).iter().find_map(|u| u.id).expect("слово известно");
    assert!(!m.kin(id).is_empty(), "у слова нет родни: {:?}", m.split_of(id).unwrap().iter().map(|&p| m.store.text(p)).collect::<Vec<_>>());
}
#[test]
fn exact_phrase_comes_first() {
    let mut m = Memory::new();
    m.ingest("a", (verse(300) + "вода горит тихо.\nвода и камень, горит огонь.\nтихо горит вода.\n").as_bytes()).unwrap();
    let (_, p, _) = m.ask("тихо горит вода", 3);
    assert!(m.text(p[0].from, p[0].to).contains("тихо горит вода"));
}
#[test]
fn files_of_the_first_format_still_open() {
    let m = Memory::load(include_bytes!("data/first-format.ax")).unwrap();
    assert!(!m.ask("Барсик", 3).1.is_empty());
    assert_eq!(Memory::load(&m.save()).unwrap().save(), m.save());
}

#[test]
fn a_question_is_cut_by_the_right_experience() {
    let mut m = Memory::new();
    m.ingest("игры", chess(60).as_bytes()).unwrap();
    let mut x = noise(4000, 11);
    for i in (0..x.len()).step_by(5) { x[i] = 0 }
    m.ingest("двоичное", &x).unwrap();
    m.ingest("стихи", verse(800).as_bytes()).unwrap();
    assert!(m.read(b"2.Nf3 Nc6").iter().all(|u| u.id.is_some()));
    assert!(m.read("ветер, камень".as_bytes()).iter().all(|u| u.id.is_some()));
}

fn wrapped(n: usize) -> String {
    let f = ["load", "save", "open", "close", "merge", "split"];
    (0..n).map(|i| format!("{{\"content\":\"import os\\nimport {0}\\n\\ndef {0}(path):\\n    print(\\\"{1}\\\")\\n    return os.path.join(path, {1})\\n\",\"path\":\"src\\/{0}.py\",\"size\":{2},\"note\":\"\\u0444\"}}\n", f[i % 6], f[(i * 5 + 1) % 6], i * 37)).collect()
}
#[test]
fn code_inside_json_is_read_as_code() {
    use axmv2::kinds::*;
    let t = wrapped(80);
    assert_eq!(detect(t.as_bytes()), JSON);
    let mut m = Memory::new();
    m.ingest("код", t.as_bytes()).unwrap();
    assert_eq!(m.piece_bytes(&m.pieces[0]), t.as_bytes());
    for id in 256..m.store.len() as Id {
        if m.store.on(id, WORD) && !m.store.on(id, SIGN) { assert!(!m.store.text(id).contains("\\n"), "{}", m.store.text(id)) }
    }
    // Вопрос с настоящими кавычками и переносом находит обёрнутый текст.
    let (_, p, _) = m.ask("print(\"save\")\n    return", 2);
    assert!(m.text(p[0].from, p[0].to).contains("print(\"save\")\n    return"), "{}", m.text(p[0].from, p[0].to));
}
#[test]
fn wrapping_is_removed_only_for_show() {
    use axmv2::kinds::unwrap;
    assert_eq!(unwrap(r#"a\nb \"c\" \\d \u0444 \ud83d\ude42 \q \"#), "a\nb \"c\" \\d ф 🙂 \\q \\");
}

#[test]
fn a_link_is_not_mistaken_for_a_word() {
    let mut m = Memory::new();
    m.ingest("код", wrapped(300).as_bytes()).unwrap();
    let mut x = noise(4000, 11);
    for i in (0..x.len()).step_by(5) { x[i] = 0 }
    m.ingest("двоичное", &x).unwrap();
    for q in ["return os", "path):", "import"] { assert!(!m.ask(q, 2).1.is_empty(), "{q}") }
}

#[test]
fn memory_can_reread_itself() {
    let mut m = Memory::new();
    m.ingest_as("код", wrapped(60).as_bytes(), Some(axmv2::kinds::SELF)).unwrap();
    m.ingest("стихи", verse(300).as_bytes()).unwrap();
    m.ingest("ещё раз", verse(300).as_bytes()).unwrap();
    let n = m.reread().unwrap();
    assert_eq!(n.pieces.iter().map(|p| (p.name.clone(), p.seen)).collect::<Vec<_>>(), [("код".into(), 1), ("стихи".into(), 2)]);
    for (a, b) in m.pieces.iter().zip(&n.pieces) { assert_eq!(m.piece_bytes(a), n.piece_bytes(b)) }
    assert_eq!(n.rules[n.pieces[0].rule as usize].kind, axmv2::kinds::JSON);
}

#[test]
fn missing_forms_are_assembled_and_not_stored() {
    let stems = ["камен", "дорог", "вечер", "голос", "корабл", "зерка", "облак", "молни", "бере", "звезд"];
    let ends = ["ами", "ого", "ный", "ость", "ение", "ях"];
    let mut m = Memory::new();
    let text: String = (0..60).filter(|i| *i != 23).map(|i| format!("{}{} ", stems[i % 10], ends[i / 10])).collect::<String>().repeat(6) + "\nи всё это.\n";
    let hole = format!("{}{}", stems[3], ends[2]);
    m.ingest("слова", text.as_bytes()).unwrap();
    let was = m.save();
    let v = m.variants(0, None, 5);
    assert_eq!(axmv2::show(&v[0].bytes), hole);
    assert!(m.would_make(hole.as_bytes()).is_some());
    assert!(m.would_make("камендорог".as_bytes()).is_none());
    assert_eq!(m.save(), was);
}

#[test]
fn a_sorted_word_set_is_cut_into_words() {
    use axmv2::kinds::{detect, LIST, SELF};
    let stems = ["камен", "камеш", "камин", "капел", "капус", "карав", "караул", "карма", "картин", "карто", "каска", "кастр", "катал", "катер", "каток", "качел", "кашта", "каюта", "квадр", "кварт", "кедр", "кефир", "кисел", "китай"];
    let t: String = stems.iter().map(|s| format!("{s}ный, {s}ного, {s}ному\n")).collect();
    assert_eq!(detect(t.as_bytes()), LIST);
    assert_eq!(detect("Мой дядя самых честных правил, когда не в шутку занемог.\n".repeat(30).as_bytes()), SELF);
    let mut m = Memory::new();
    m.ingest("набор", t.as_bytes()).unwrap();
    assert_eq!(m.piece_bytes(&m.pieces[0]), t.as_bytes());
    let id = m.read("караулному".as_bytes())[0].id.unwrap();
    assert!(m.store.on(id, WORD));
    // Слова набора служат обычному тексту.
    assert!(axmv2::kinds::akin(SELF, LIST));
}

#[test]
fn phrases_are_spliced_from_two_and_not_stored() {
    let who = ["Старый мастер", "Молодой капитан", "Усталый путник", "Весёлый музыкант", "Строгий учитель", "Седой рыбак"];
    let end = ["красивую лодку", "далёкую звезду", "забытую песню", "широкую дорогу", "холодную воду", "зелёную рощу"];
    let mut t = String::new();
    for i in 0..6 { t += &format!("{} каждое утро видел {} у берега\n", who[i], end[i]) }
    // Обычный текст вокруг: слова в разном порядке, строка кончается разными словами.
    let w = ["ветер", "море", "лес", "город", "зима", "птица", "камень", "огонь", "снег", "поле", "мост", "дом", "сад", "река", "гора", "туман", "парус", "волна", "окно", "тень"];
    let mut r = 7usize;
    for _ in 0..400 {
        let mut line = vec![];
        for _ in 0..6 { r = (r * 1_103_515_245 + 12_345) % 2_147_483_648; line.push(w[(r >> 16) % w.len()]) }
        t += &(line.join(" ") + "\n");
    }
    let mut m = Memory::new();
    m.ingest("текст", t.as_bytes()).unwrap();
    let was = m.save();
    let id = m.read("мастер".as_bytes())[0].id.unwrap();
    let v = m.phrases_from(id, 10, 0.0);
    assert!(!v.is_empty());
    for s in &v {
        let whole = m.spliced_text(s).concat();
        assert!(whole.contains("мастер"), "{whole}");
        assert!(!t.contains(whole.trim()), "{whole}");
        // Обе половины бывшие: вместе с серединой каждая стоит в тексте.
        let [l, j, r] = m.spliced_text(s);
        assert!(t.contains(&format!("{l}{j}")) && t.contains(&format!("{j}{r}")), "{l}|{j}|{r}");
    }
    assert_eq!(m.save(), was);
}

#[test]
fn a_border_stays_a_border_when_it_is_a_word_elsewhere() {
    let mut m = Memory::new();
    let w = ["ветер", "море", "лес", "город", "зима", "птица", "камень", "огонь", "снег", "поле", "мост", "дом", "сад", "река", "гора", "туман", "парус", "волна", "окно", "тень"];
    let mut r = 7usize;
    let t: String = (0..3000).map(|_| { r = (r * 1_103_515_245 + 12_345) % 2_147_483_648; format!("{}{} ", w[(r >> 16) % w.len()], if r >> 20 & 3 == 0 { "." } else { "" }) }).collect();
    m.ingest("текст", t.as_bytes()).unwrap();
    let dot = b'.' as Id;
    assert!(m.rules[0].edges.contains(&dot));
    // Другой кусок положил точку ещё и на полку слов.
    m.store.shelf[dot as usize] |= WORD;
    let p = m.row.iter().position(|&x| x == dot).unwrap();
    assert_ne!(m.next_word(p - 1), Some(dot));
    assert_ne!(m.prev_word(p + 1), Some(dot));
    assert!(!m.is_word_in(dot, &m.rules[0].edges));
}

#[test]
fn passports_match_the_code() {
    use axmv2::passport::{all, page, FIELDS, FILES};
    use std::collections::BTreeSet;
    let files: BTreeSet<String> = std::fs::read_dir("src").unwrap().map(|f| f.unwrap().file_name().to_string_lossy().trim_end_matches(".rs").into()).collect();
    assert_eq!(files, FILES.iter().map(|f| f.0.to_string()).collect(), "у каждого модуля есть паспорт");
    for (p, (_, src)) in all().iter().zip(FILES) {
        assert_eq!(p.fields.iter().map(|f| f.0).collect::<Vec<_>>(), FIELDS, "{}", p.module);
        assert!(p.fields.iter().all(|f| !f.1.is_empty()), "{}", p.module);
        if p.module == "lib" { continue }
        // Поле «зовёт» сверяется с настоящими ссылками на модули.
        let code: String = src.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        let mut real = BTreeSet::new();
        for (m, _) in FILES {
            if m == p.module || m == "lib" || m == "main" { continue }
            let hit = code.split(['\n', ';']).any(|l| ["crate::", "axmv2::"].iter().any(|k| l.contains(&format!("{k}{m}"))
                || l.split(&format!("{k}{{")).nth(1).is_some_and(|g| g.split([',', '{', '}', ' ']).any(|w| w.split("::").next() == Some(m)))));
            if hit { real.insert(m); }
        }
        let said: BTreeSet<&str> = p.calls().into_iter().collect();
        assert_eq!(said, real, "{}: слева паспорт, справа код", p.module);
    }
    assert_eq!(std::fs::read_to_string("PASSPORTS.md").unwrap_or_default(), page(), "обновить: cargo run --release -- passport > PASSPORTS.md");
}

#[test]
fn documents_point_to_real_things() {
    let read = |f: &str| std::fs::read_to_string(f).unwrap();
    for f in ["README.md", "GUIDE.md", "SPEC.md", "PASSPORTS.md", "CHANGELOG.md"] {
        for l in read(f).split("](").skip(1).filter_map(|x| x.split(')').next()) {
            if !l.starts_with("http") { assert!(std::path::Path::new(l.split('#').next().unwrap()).exists(), "{f}: {l}") }
        }
    }
    let guide = read("GUIDE.md");
    for (m, _) in axmv2::passport::FILES { if !["main", "lib"].contains(&m) { assert!(guide.contains(&format!("| `{m}` |")), "в руководстве нет модуля {m}") } }
    let v = env!("CARGO_PKG_VERSION");
    assert!(read("CHANGELOG.md").contains(&format!("## {v},")), "в истории нет версии {v}");
}

#[test]
fn resting_on_disk_changes_nothing() {
    let d = dir("rest");
    let _ = std::fs::remove_dir_all(&d);
    let json = wrapped(40);
    let list: String = (0..60).map(|i| format!("слово{}, словами{}, словом{}\n", "абвгд".chars().nth(i % 5).unwrap(), i, i)).collect();
    let pieces: Vec<(&str, Vec<u8>)> = vec![("стих", verse(400).into_bytes()), ("шум", noise(3000, 7)), ("партии", chess(60).into_bytes()), ("json", json.into()), ("список", list.into_bytes()),
        ("китай", "玄德曰：曹操引軍至。玄德與關張同行，曹操大怒。".repeat(200).into_bytes()), ("ещё стих", verse(700).into_bytes()), ("байт", vec![0])];
    let mut whole = Memory::new();
    let mut k = Disk::open(&d).unwrap();
    for (n, b) in &pieces {
        whole.ingest(n, b).unwrap();
        k.ingest(n, b, None).unwrap();
        k.checkpoint().unwrap();
        assert_eq!(k.mem.ram(), 0, "после снимка память ничего не держит при себе");
        assert!(k.mem.save() == whole.save(), "{n}: память разошлась");
        for id in 0..whole.store.len() as Id {
            assert!(k.mem.at(id).eq(whole.at(id)), "{n}: места вещи {id}");
            assert_eq!(k.mem.kin(id), whole.kin(id));
            assert!(k.mem.store.up(id).eq(whole.store.up(id)));
        }
    }
    let ask = |m: &Memory| ["мой дядя", "e4 e5", "玄德", "слово"].map(|q| axmv2::api::look(m, "ask", q.as_bytes()).unwrap());
    assert_eq!(ask(&k.mem), ask(&whole));
    // Перечитывание с откладыванием и без него даёт одно и то же.
    assert!(k.reread().unwrap().save() == whole.reread().unwrap().save());
    // Снимок открывается заново, повреждённый отклоняется в любом месте.
    drop(k);
    let snap = d.join("snapshot.ax");
    assert!(Disk::open(&d).unwrap().mem.save() == whole.save());
    let good = std::fs::read(&snap).unwrap();
    let mut x = 12345u32;
    for _ in 0..60 {
        x ^= x << 13; x ^= x >> 17; x ^= x << 5;
        let at = x as usize % good.len();
        let mut bad = good.clone();
        bad[at] ^= 1 << (x >> 29);
        std::fs::write(&snap, &bad).unwrap();
        // Пустоты между разделами не значат ничего: там память обязана остаться прежней.
        if let Ok(m) = Disk::open(&d) { assert!(m.mem.save() == whole.save(), "пропущено повреждение в {at}") }
    }
    for n in [0, 5, 11, 12, 100, good.len() / 2, good.len() - 65536 * 2] { std::fs::write(&snap, &good[..n]).unwrap(); assert!(Disk::open(&d).is_err(), "обрезок {n}") }
}

/// Главы двух предметов по очереди; слова внутри главы стоят как попало.
fn topics(k: usize) -> String {
    let w = ["море", "волна", "парус", "берег", "ветер", "якорь", "чайка", "шторм", "огонь", "зола", "уголь", "пепел", "искра", "дым", "печь", "жар"];
    let mut x = 12345u32;
    (0..k).map(|i| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; format!("{}{}", w[i / 120 % 2 * 8 + x as usize % 8], if i % 7 == 6 { ".\n" } else { " " }) }).collect()
}
#[test]
fn sense_knows_the_subject_without_common_words() {
    use axmv2::{focus::Focus, sense::Sense};
    let mut m = Memory::new();
    m.ingest("a", topics(12_000).as_bytes()).unwrap();
    let before = m.save();
    let s = Sense::default().learn(&m, 1.0, |_, _| ());
    assert!(m.save() == before, "учёба не меняет память");
    let judge = |m: &Memory, s: &Sense| {
        let v = Focus::new(m, Some(s), "море волна парус").unwrap().weigh(&["якорь чайка шторм", "пепел искра дым"]);
        assert!(v[0].0 > v[1].0 + 1.0, "{v:?}");
        v
    };
    let v = judge(&m, &s);
    // Без чутья общих слов нет, и судить не по чему.
    let bare = Focus::new(&m, None, "море волна парус").map(|f| f.weigh(&["якорь чайка шторм", "пепел искра дым"]));
    assert!(bare.is_none_or(|b| b[0].0 == b[1].0));
    // Файл возвращает то же чутьё, повреждённый отклоняется, перечитывание памяти ему не мешает.
    let d = dir("sense");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("sense.ax");
    assert!(Sense::load(&f).unwrap().is_none());
    s.save(&f).unwrap();
    let t = Sense::load(&f).unwrap().unwrap();
    assert_eq!(judge(&m, &t), v);
    assert_eq!(judge(&m.reread().unwrap(), &t), v);
    let good = std::fs::read(&f).unwrap();
    for at in [0, 9, 21, good.len() / 2, good.len() - 1] { let mut b = good.clone(); b[at] ^= 4; std::fs::write(&f, &b).unwrap(); assert!(Sense::load(&f).is_err(), "{at}") }
    std::fs::write(&f, &good[..good.len() / 2]).unwrap();
    assert!(Sense::load(&f).is_err());
    // Новое чтение видно, доучивание сохраняет прежнее.
    assert!(t.fatigue(&m) == 0);
    m.ingest("b", verse(900).as_bytes()).unwrap();
    assert!(t.fatigue(&m) > 0);
    let more = t.clone().learn(&m, 1.0, |_, _| ());
    assert!(more.fatigue(&m) == 0 && more.len() > t.len());
    judge(&m, &more);
}
#[test]
fn a_path_is_made_of_what_was_read() {
    use axmv2::focus::Focus;
    let mut m = Memory::new();
    m.ingest("a", verse(300).as_bytes()).unwrap();
    m.ingest("b", format!("{}Мост ведёт в город, где стоит старая башня. {}", verse(42), verse(43)).as_bytes()).unwrap();
    m.ingest("c", format!("{}Рядом старая башня у моря, под ней спит дракон. {}", verse(40), verse(41)).as_bytes()).unwrap();
    let before = m.save();
    let f = Focus::new(&m, None, "дракон спит").unwrap();
    let p = f.paths("Мост");
    let ends = p[0].parts.last().unwrap();
    assert!(m.text(ends.0, ends.1 + 1).contains("дракон"), "{:?}", p.iter().map(|p| p.parts.iter().map(|x| m.text(x.0, x.1 + 1)).collect::<Vec<_>>()).collect::<Vec<_>>());
    let whole: Vec<String> = m.pieces.iter().map(|p| String::from_utf8(m.piece_bytes(p)).unwrap()).collect();
    for p in &p {
        assert!((0.0..=1.001).contains(&p.reach));
        for &(a, b) in &p.parts { assert!(a <= b && whole[m.piece_at(a)].contains(&m.text(a, b + 1))) }
    }
    assert!(p.windows(2).all(|w| w[0].reach >= w[1].reach));
    assert!(f.paths("Мост").iter().zip(&p).all(|(a, b)| a.parts == b.parts), "ответ всегда один");
    assert!(f.paths("квазар").is_empty(), "неизвестное начало никуда не ведёт");
    assert!(Focus::new(&m, None, "").is_none());
    assert!(m.save() == before);
}

#[test]
fn sleep_broken_and_resumed_gives_the_same() {
    use axmv2::{sense::{Sense, Study}, sleep};
    let mut m = Memory::new();
    m.ingest("a", topics(5000).as_bytes()).unwrap();
    let whole = Sense::default().learn(&m, 1.0, |_, _| ());
    // Прерванная в памяти учёба продолжается с того же урока: итог тот же до бита.
    let d = dir("sleep");
    std::fs::create_dir_all(&d).unwrap();
    let mut n = sleep::Night::begin(&d, &m).unwrap();
    let mut k = 0;
    while !n.go(|_| { k += 1; k % 7 == 0 }) {}
    n.end().unwrap();
    whole.save(&d.join("whole.ax")).unwrap();
    assert!(std::fs::read(d.join("whole.ax")).unwrap() == std::fs::read(d.join("sense.ax")).unwrap());
    assert!(sleep::Night::begin(&d, &m).is_none(), "нового нет, спать незачем");
    // Отложенная на диск помнит, сколько осталось, и не выдаёт себя за законченную.
    m.ingest("b", format!("{}{}", verse(900), topics(3000)).as_bytes()).unwrap();
    let mut n = sleep::Night::begin(&d, &m).unwrap();
    let mut k = 0;
    while n.round() < 3 { k += 1; n.go(|s| s.round >= 3 || k > 100_000); }
    let rounds = n.rounds();
    n.lay().unwrap();
    let part = Sense::load(&d.join("sense.part")).unwrap().unwrap();
    assert_eq!(part.left, rounds - 3);
    assert!(part.fatigue(&m) > 0 && part.learned.len() == 1);
    assert_eq!(sleep::Night::begin(&d, &m).unwrap().rounds(), rounds - 3);
    // Пришло ещё новое: оно проходит полный курс.
    m.ingest("c", topics(4100).as_bytes()).unwrap();
    assert_eq!(sleep::Night::begin(&d, &m).unwrap().rounds(), rounds);
    // Испорченный черновик не мешает: учёба начинается с последнего готового.
    std::fs::write(d.join("sense.part"), b"AXSENSE2 not").unwrap();
    assert_eq!(Study::new(Sense::load(&d.join("sense.ax")).unwrap().unwrap(), &m, &m.pieces, 1.0).rounds, sleep::Night::begin(&d, &m).unwrap().rounds());
    // Битый байт книгу не портит, шум речью не считается.
    let mut m = Memory::new();
    m.ingest("a", &[&[0xb0], topics(3000).as_bytes()].concat()).unwrap();
    m.ingest("шум", &noise(30_000, 5)).unwrap();
    assert_eq!(Sense::default().fatigue(&m), m.pieces[0].born as u64);
    // Короткие записи учатся вместе.
    let mut m = Memory::new();
    m.ingest("a", topics(5000).as_bytes()).unwrap();
    for i in 0..40 { m.ingest(&i.to_string(), topics(5000).chars().skip(i * 401).take(700).collect::<String>().as_bytes()).unwrap(); }
    let s = Sense::default().learn(&m, 1.0, |_, _| ());
    assert!(s.learned.len() > 30, "{}", s.learned.len());
    assert_eq!(s.fatigue(&m), 0);
}
#[test]
fn power_is_read_from_the_system() {
    use axmv2::sleep::{due, plugged_at, TIRED, WORN};
    let d = dir("power");
    assert!(plugged_at(&d), "ничего не известно: считается, что в сети");
    let put = |n: &str, f: &[(&str, &str)]| { std::fs::create_dir_all(d.join(n)).unwrap(); for (k, v) in f { std::fs::write(d.join(n).join(k), format!("{v}\n")).unwrap() } };
    put("mouse", &[("type", "Battery"), ("scope", "Device")]);
    assert!(plugged_at(&d), "батарея мыши не в счёт");
    put("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
    put("AC", &[("type", "Mains"), ("online", "0")]);
    assert!(!plugged_at(&d));
    put("AC", &[("online", "1")]);
    assert!(plugged_at(&d));
    assert!(due(TIRED, true) && !due(TIRED, false) && due(WORN, false) && !due(TIRED - 1, true));
}
#[test]
fn the_chronicle_keeps_the_hour() {
    use axmv2::times::{Moment, Times, What};
    let d = dir("times");
    let mut k = Disk::open(&d).unwrap();
    k.ingest("a", verse(50).as_bytes(), None).unwrap();
    k.ingest("a", verse(50).as_bytes(), None).unwrap();
    let t = Times::new(&d);
    let all = t.all().unwrap();
    assert_eq!(all.iter().map(|x| x.what).collect::<Vec<_>>(), [Some(What::Read), Some(What::Again)]);
    assert!(all[0].of == k.mem.pieces[0].hash && all[0].much > 0 && all[1].much == 0 && all[1].when >= all[0].when);
    // Обрыв посреди строки: теряется только она, следующая встаёт на место.
    let f = d.join("times.ax");
    let mut b = std::fs::read(&f).unwrap();
    b.extend([7; 13]);
    std::fs::write(&f, &b).unwrap();
    assert_eq!(t.all().unwrap(), all);
    t.note(What::Slept, 0, 5);
    assert_eq!(t.all().unwrap().len(), 3);
    // Испорченная строка пропускается, остальные целы.
    let mut b = std::fs::read(&f).unwrap();
    b[8 + 45] ^= 1;
    std::fs::write(&f, &b).unwrap();
    assert_eq!(t.all().unwrap().len(), 2);
    let at = |when, zone| Moment { when, zone, what: None, of: 0, much: 0 }.text();
    assert_eq!([at(0, 0), at(1_709_164_800, 60), at(1_798_761_599, 60), at(0, -60)], ["1970-01-01 00:00", "2024-02-29 01:00", "2027-01-01 00:59", "1969-12-31 23:00"]);
}

#[test]
fn patterns_have_no_names() {
    use axmv2::{frames::{Frames, FILE}, seek_frames::seek};
    // Одно строение у разных слов; порядок важен, соседство нет.
    let ids = |t: &str| { let mut n: Vec<String> = vec![]; t.split(' ').map(|w| n.iter().position(|x| x == w).unwrap_or_else(|| { n.push(w.into()); n.len() - 1 }) as u32).collect::<Vec<_>>() };
    let form = |t: &str| seek(&ids(t)).iter().map(|f| f.form()).collect::<Vec<_>>();
    assert_eq!(form("a b c d e x a b y d e"), ["=~="]);
    assert_eq!(form("у моря стоит старый дом и у моря стоит новый дом и"), form("e4 e5 Nf3 Nc6 Bb5 a6 e4 e5 Nf3 Nf6 Bb5 a6"));
    assert_eq!(form("a b d e x a b c d e"), ["=+="]);
    assert_eq!(form("a b c d e x a b d e"), ["=-="]);
    assert_eq!(form("a b c d e f g x a b y d e z g"), ["=~=~="]);
    assert!(form("a b c d e f g h").is_empty() && form("a b c d e a b c d e").is_empty(), "простой повтор узором с заменой не считается");
    // Перемешанный ряд узоров почти не даёт.
    let row: Vec<u32> = (0..6400u32).map(|i| if i % 8 == 4 || i % 32 > 15 { 10_000 + i } else { (i % 8) + i / 32 * 8 }).collect();
    let mut z = row.clone();
    let mut x = 77u64;
    for b in z.chunks_mut(32) { for i in (1..b.len()).rev() { x ^= x << 13; x ^= x >> 7; x ^= x << 17; b.swap(i, (x % (i as u64 + 1)) as usize) } }
    let (n, k) = (seek(&row).len(), seek(&z).len());
    assert!(n == 200 && k * 5 < n, "{n} и {k}");
    // В памяти: узор виден из чужого текста, слова берутся по местам.
    let mut m = Memory::new();
    m.ingest("a", format!("{}на горе стоит белый храм и на горе стоит чёрный храм и {}", verse(200), verse(201)).as_bytes()).unwrap();
    let f = Frames::default().grow(&m);
    let before = m.save();
    let (said, _, seen) = f.like(&m, "в этом теле живёт в этом доме живёт").unwrap();
    assert_eq!(said.form(), "=~=");
    assert!(!seen.is_empty());
    let white = m.read("белый".as_bytes())[0].id.unwrap();
    let black = m.read("чёрный".as_bytes())[0].id.unwrap();
    let s = f.swaps(&m, white);
    assert_eq!(s.iter().map(|x| x.0).collect::<Vec<_>>(), [black]);
    let [x, y] = s[0].1[0].text(&m);
    assert!(x.contains("горе стоит [белый] храм") && y.contains("горе стоит [чёрный] храм"), "{x} | {y}");
    assert!(f.like(&m, "ни одного общего слова").is_none());
    assert!(m.save() == before);
    // Файл, порча, дополнение новым.
    let d = dir("frames");
    std::fs::create_dir_all(&d).unwrap();
    let all = |f: &Frames, m: &Memory| { let mut v = vec![]; f.each(m, |s| v.push(format!("{s:?}"))); v };
    let was = all(&Frames::of(&d, &m).unwrap(), &m);
    assert_eq!(all(&Frames::load(&d.join(FILE)).unwrap().unwrap(), &m), was);
    m.ingest("b", verse(900).as_bytes()).unwrap();
    let old = Frames::load(&d.join(FILE)).unwrap().unwrap();
    assert!(!old.fresh(&m));
    let grown = Frames::of(&d, &m).unwrap();
    assert!(grown.fresh(&m) && grown.len() >= old.len());
    assert_eq!(all(&grown, &m), all(&Frames::default().grow(&m), &m), "дополненное не отличается от собранного сразу");
    let good = std::fs::read(d.join(FILE)).unwrap();
    for at in [0, 9, good.len() / 2, good.len() - 1] { let mut b = good.clone(); b[at] ^= 8; std::fs::write(d.join(FILE), &b).unwrap(); assert!(Frames::load(&d.join(FILE)).is_err()); }
    assert_eq!(all(&Frames::of(&d, &m).unwrap(), &m), all(&grown, &m), "испорченный файл собирается заново");
}

/// Отрывок для языковой модели стоит в тексте дословно, а оглавление с теми
/// же словами уступает связному тексту.
#[test]
fn whole_passages() {
    let mut m = Memory::new();
    let list: String = (1..60).map(|i| format!("Маяк . . . . . . . . {i} Смотритель . . . . . . {} ", i + 1)).collect();
    let tale = "Смотритель поднялся наверх и зажёг маяк. Море было тёмным, но корабли уже видели свет. Утром он гасил огонь и спал до полудня. ";
    m.ingest("оглавление", list.as_bytes()).unwrap();
    m.ingest("рассказ", format!("{}{tale}{}", verse(1), verse(2)).as_bytes()).unwrap();
    let v = axmv2::recall::recall(&m, "кто смотритель и где маяк", 5);
    assert!(!v.is_empty() && v.len() <= 5);
    assert_eq!(m.pieces[v[0].piece].name, "рассказ", "{}", v[0].text(&m));
    assert!(v[0].text(&m).contains("Смотритель поднялся наверх и зажёг маяк."));
    for p in &v {
        let whole = String::from_utf8(m.piece_bytes(&m.pieces[p.piece])).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(whole.contains(&p.text(&m)) && p.from < p.to);
        assert!(v.iter().filter(|x| x.piece == p.piece).count() <= 2);
    }
    assert!(axmv2::recall::recall(&m, "", 5).is_empty() && axmv2::recall::recall(&m, "ъъъъ", 5).is_empty());
}
