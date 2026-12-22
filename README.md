# Axiom (axmv2)

Память примитивов с настоящими полками. Читает любые данные, раскладывает их на биты, байты, знаки, части, слова и связки, хранит каждую вещь один раз и помнит связи вниз и вверх. Прочитанное возвращается байт в байт.

Rust, без сторонних библиотек. Внутри нет словарей, алфавитов и нейросети.

## Запуск

    cargo build --release
    ./target/release/axmv2 память read книга.txt партии.pgn
    ./target/release/axmv2 память ask Кришна
    ./target/release/axmv2 память shelves
    ./target/release/axmv2 память make сознание
    ./target/release/axmv2 память new "текст, который надо проверить"

`память` это папка со снимком и журналом. Тип данных определяется сам; назвать его явно: `read --as games файл` (`self`, `games`, `dense`, `json`, `words`). После обновления движка: `./target/release/axmv2 память reread`.

Служба для других программ: `./target/release/axmv2 память serve`. Готовый файл для Linux: [последняя версия](https://github.com/dchrnv/axmv2/releases/latest).

Страница с тем же движком в браузере:

    python3 -m http.server -d page

После изменения движка её обновляет `./build-page.sh`.

## Устройство

| Файл | Что это |
|---|---|
| `src/store.rs` | хранилище: одна вещь один раз, адрес по содержимому |
| `src/kinds.rs` | типы данных: подсказки искалкам |
| `src/seek_signs.rs` | искалка знаков |
| `src/seek_borders.rs` | искалка границ |
| `src/seek_parts.rs` | искалка частей слова |
| `src/seek_repeats.rs` | искалка повторов любой длины |
| `src/assemble.rs` | сборка вариантов, которых ещё не было |
| `src/splice.rs` | сборка фраз из двух бывших |
| `src/memory.rs` | приём, вопросы, мера нового |
| `src/disk.rs` | снимок, журнал, много читателей и один писатель |
| `src/api.rs` | вход для страницы |
| `src/terminal.rs` | ответы словами |
| `src/serve.rs` | служба: ответы программам по адресу |
| `src/passport.rs` | паспорта модулей: чтение и вывод |

Начать отсюда: [GUIDE.md](GUIDE.md), руководство. Паспорта модулей: [PASSPORTS.md](PASSPORTS.md). Подробно: [SPEC.md](SPEC.md). История: [CHANGELOG.md](CHANGELOG.md).

## Проверки

    cargo test --release
    cargo run --release --example measure книга.txt
    cargo run --release --example corpus one файлы…
    cargo run --release --example learning прошлое… новая-книга

## Прежний движок

До версии 0.2.0 здесь лежала копия [axmg](https://github.com/dchrnv/axmg). Она сохранена в истории: коммит `d35a3d1`, тег `axmg-copy`.

Лицензия: AGPL-3.0-or-later.
