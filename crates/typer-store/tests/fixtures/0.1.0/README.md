# Фикстуры 0.1.0

Настоящие файлы данных 0.1.0, записанные Swift-кодом приложения
(`App/Sources/TyperKit`: `ChatStore`, `SettingsStore`, `CredentialStore`),
для тестов миграции в `crates/typer-store/tests/migration.rs`.

| Файл | Что внутри |
|---|---|
| `chats.json` | 4 чата: закреплённый «Сервер 1» (сообщения: закреплённое с двумя отправками, прерванное с `stoppedSettings`, секретное, неудачное, отметка набора учётных данных), «Сервер 2» с файлом подключения, «Отладка» с сохранённым устройством Windows App, «Чужой» другого клиента с очищенной историей |
| `settings.json` | нестандартные глобальные настройки: сочетания F5 и Return (⌃⌥⌘ и ⌃⌥⇧⌘), второй клиент, режим подтверждения `always` |
| `credentials.json` | зашифрованные записи двух сессий («Сервер 1» — две записи, «Чужой» — одна) |
| `key.hex` | тестовый 256-битный ключ шифрования, 64 hex-символа |
| `generator.swift.txt` | исходник генератора (`main.swift`) |

Ключ в `key.hex` существует только для тестов; настоящих данных в файлах нет.

## Как сгенерированы

Генератор — временный Swift-пакет, у которого цель `TyperKit` — ссылка на
`App/Sources/TyperKit` (сам `App/` не меняется), плюс исполняемая цель с
`main.swift` из `generator.swift.txt`. Структура пакета:

```
Package.swift                 # platforms: .macOS(.v26), swiftLanguageModes: [.v5]
Sources/TyperKit  ->  <репозиторий>/App/Sources/TyperKit   (символическая ссылка)
Sources/Gen/main.swift        # generator.swift.txt
```

Запуск (нужен Xcode, `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`):

```
swift run Gen crates/typer-store/tests/fixtures/0.1.0
```

Генератор использует `@testable import TyperKit` (нужна отладочная сборка).
Идентификаторы сообщений и чатов случайны при каждом запуске, поэтому после
перегенерации в `migration.rs` придётся поправить только проверки, где
записан конкретный UUID (сейчас — `6E927AFB-…` для первого сообщения).
Даты, тексты и ключ детерминированы.
