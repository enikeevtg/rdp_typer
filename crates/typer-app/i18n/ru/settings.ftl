# Настройки (владелец: U2).

settings-title = Настройки

# RDP-клиенты.
settings-clients-title = RDP-клиенты
settings-clients-empty = Добавьте RDP-клиент, чтобы увидеть его сессии.
settings-client-name = Название
settings-client-id = Идентификатор клиента
settings-client-titles = Служебные окна, через запятую
settings-client-modes = Есть режимы клавиатуры (Unicode/Scancode)
settings-client-remove = Удалить клиента
settings-clients-add = Добавить из запущенных приложений
settings-clients-add-none = Нет подходящих приложений
settings-clients-invalid = У каждого RDP-клиента должен быть свой непустой идентификатор.
settings-clients-footer = В список RDP-сессий попадают окна подключений этих приложений. Укажите заголовки служебных окон, которые нужно пропускать.

# Настройки новой сессии и поля настроек чата.
settings-new-session-title = Настройки новой RDP-сессии
settings-new-session-footer = Для первой RDP-сессии клиента. Новые сессии наследуют настройки последней использованной сессии этого клиента.
settings-newline = Перевод строки
settings-newline-enter = Enter
settings-newline-shift-enter = ⇧Enter
settings-strip-indent = Без начальных отступов
settings-strip-indent-hint = Для редакторов с автоотступом: отступы строк не набираются.
settings-pause = Пауза между символами
settings-hold = Удержание клавиши
settings-ms = { $value } мс
settings-decrease = Меньше
settings-increase = Больше

# Сочетания.
settings-hotkeys-title = Сочетания
settings-hotkey-type-clipboard = Набрать буфер обмена
settings-hotkey-type-clipboard-secret = То же без сохранения в историю
settings-hotkey-collide = Сочетания совпадают
settings-hotkeys-footer = Набор начнётся, когда отпущены все клавиши сочетания.
settings-hotkey-recording = Нажмите сочетание…
settings-hotkey-cancel-hint = Esc — отмена
settings-hotkey-record-help = Нажмите, чтобы записать новое сочетание
settings-hotkey-need-mac = Нужен ⌃, ⌥ или ⌘
settings-hotkey-need-other = Нужен Ctrl, Alt или Win
settings-hotkey-unknown-key = Эта клавиша не подходит
settings-hotkey-space = Пробел
settings-hotkey-error-unsupported = Сочетания не поддерживаются на этой ОС.
settings-hotkey-error-occupied = Сочетание занято другой программой или системой.
settings-hotkey-error-unknown-key = Неизвестная клавиша: { $key }.
settings-hotkey-error-failed = Не удалось зарегистрировать сочетание: { $message }

# Набор и история.
settings-typing-title = Набор
settings-keyboard-mode = Переключать режим Windows App
settings-keyboard-mode-hint = Перед набором включать Unicode, после — вернуть Scancode.
settings-confirm-threshold = Подтверждать текст длиннее
settings-history-title = История
settings-history-limit = Хранить незакреплённых сообщений на сессию
settings-inactive-days = Удалять закрытые RDP-сессии через
settings-days-count =
    { $count ->
        [one] { $formatted } день
        [few] { $formatted } дня
       *[other] { $formatted } дней
    }

# Запрос Touch ID или пароля: раздел появится на этапе 5.

# Автозапуск.
settings-login = Открывать при входе в систему
settings-login-error-unsupported = Автозапуск не поддерживается на этой ОС.
settings-login-error-approval = Нужно разрешение в системных настройках.
settings-login-error-failed = Ошибка автозапуска: { $message }

# Разрешения.
settings-permissions-title = Разрешения
settings-permission-accessibility = Универсальный доступ
settings-permission-input-monitoring = Мониторинг ввода
settings-permission-granted = Выдано
settings-permission-missing = Не выдано
settings-permission-request = Запросить
settings-permission-open-settings = Системные настройки
settings-permissions-footer = Нужны для поиска окон сессий, набора текста и остановки набора по нажатию клавиши.

# Настройки сессии.
settings-chat-window-title = Настройки RDP-сессии
settings-chat-fallback-title = RDP-сессия
settings-chat-saved = Изменения сохраняются сразу.
settings-connection-title = Подключение
settings-connection-method = Способ запуска
settings-connection-device = Устройство Windows App
settings-connection-file = Файл .rdp
settings-device-name = Имя устройства
settings-device-hint = Введите имя из списка Devices в Windows App. Клиент использует сохранённые в нём учётные данные.
settings-device-empty = Укажите имя устройства.
settings-file-label = Файл .rdp
settings-file-none = Не выбран
settings-file-choose = Выбрать…
settings-file-clear = Убрать привязку файла
settings-file-hint = Двойной клик по закрытой сессии открывает файл в RDP-клиенте.
settings-file-not-rdp = Выберите файл с расширением .rdp.
settings-done = Готово
