# RDP Typer

Набирает текст нажатиями клавиш в другом приложении — для RDP-сессий
(Windows App) с выключенным буфером обмена.

- Устройство и принятые решения — [docs/design.md](docs/design.md).
- Прототип для проверки на Windows App — `Prototype/`, порядок проверки —
  [docs/prototype-checks.md](docs/prototype-checks.md).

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
