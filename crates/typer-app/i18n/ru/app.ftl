# Оболочка приложения (владелец: оболочка). Экранам — свои файлы.

app-title = RDP Typer
placeholder = …

window-main-title = RDP Typer
window-settings-title = Настройки RDP Typer

menu-settings = Настройки…
menu-quit = Выйти из RDP Typer

# Меню значка в строке меню или трее.
status-open-window = Открыть RDP Typer
status-open-settings = Настройки…
status-stop = Стоп
status-quit = Выйти

# Причины остановки набора (пишутся в историю как есть).
stop-reason-user-key = нажата клавиша
stop-reason-user-modifier = нажат модификатор
stop-reason-mouse-click = клик мыши
stop-reason-focus-lost = окно RDP потеряло фокус
stop-reason-stop-requested = остановлено пользователем

# Ошибки набора.
typing-error-already-typing = Уже идёт набор
typing-error-permission-denied = Нет разрешения на отправку нажатий («Универсальный доступ»)
typing-error-client-not-frontmost = Окно клиента не впереди
typing-error-keyboard-mode-failed = Не удалось переключить режим клавиатуры
typing-error-event-creation-failed = Не удалось создать источник событий клавиатуры
typing-error-target-elevated = Окно клиента запущено от администратора: запустите RDP Typer с теми же правами
typing-error-unsupported = Набор не поддерживается на этой ОС
typing-error-other = { $message }

chars-count =
    { $count ->
        [one] { $formatted } символ
        [few] { $formatted } символа
       *[other] { $formatted } символов
    }

# Проблемы файлов данных.
storage-issue-recovered = Повреждённый файл сохранён как «{ $file }».
storage-issue-read = Не удалось прочитать «{ $file }». После устранения ошибки перезапустите приложение. { $message }
storage-issue-write = Не удалось сохранить «{ $file }». { $message }

# Отметка в истории и запрос подтверждения доступа к учётным данным.
credential-entered = Введены учётные данные «{ $name }»
credential-auth-reason = Открыть учётные данные RDP Typer
window-credentials-title = Учётные данные — { $title }
