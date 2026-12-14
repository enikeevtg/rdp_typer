# RDP Typer

Набор текста в RDP без общего буфера обмена.

RDP Typer набирает текст с Mac в удалённом окне Windows App нажатиями клавиш.

- Устройство и принятые решения — [docs/design.md](docs/design.md).
- Приложение — `App/`, проверка первой версии — [docs/app-checks.md](docs/app-checks.md).
- Прототип для проверки на Windows App — `Prototype/`, порядок проверки —
  [docs/prototype-checks.md](docs/prototype-checks.md).

## Приложение

```sh
scripts/make-cert.sh                 # один раз: сертификат подписи «RDP Typer Dev»
cd App
scripts/make-dmg.sh                  # → build/RDP-Typer-<версия>.dmg (и build/RDP Typer.app)
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer swift test
```

Части пакета: `TyperKit` — модели, контракты служб, хранилища и правила
RDP-сессий; `TyperSystem` — службы системы (набор, окна, режим клавиатуры,
сочетания, строка меню, разрешения, автозапуск); `TyperUI` — модель
приложения и окна SwiftUI; `RDPTyper` — точка входа. Версия — `App/VERSION`.
Значок — `App/Resources/AppIcon.icns`, перерисовать: `scripts/make-icon.sh`.
Проверить сборку на отдельных данных: `RDP_TYPER_DATA_DIR=<папка>`.
Данные — `~/Library/Application Support/RDP Typer/` (`chats.json`,
`settings.json`).

## Прототип

```sh
scripts/make-cert.sh                 # один раз: сертификат подписи «RDP Typer Dev»
cd Prototype
scripts/build-app.sh                 # → build/RDP Typer Proto.app
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer swift test
```

Тестам нужен Xcode (модуль `Testing`); активная папка сейчас — Command Line
Tools, поэтому `DEVELOPER_DIR` задаётся явно (или один раз
`sudo xcode-select -s /Applications/Xcode.app`).
