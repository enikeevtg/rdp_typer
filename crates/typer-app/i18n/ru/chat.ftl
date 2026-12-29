# Окно чата (владелец: U1b). Все ключи с префиксом chat-.

chat-no-selection = Выберите сессию слева
chat-untitled = Без заголовка

# Шапка.
chat-show-window = Показать окно сессии
chat-connect = Подключиться к сессии
chat-settings = Настройки RDP-сессии
chat-status-connecting = подключение…
chat-status-closed = окно закрыто
chat-status-needs-visit = окно найдено по заголовку
chat-status-open = окно открыто

# Закреплённые.
chat-pinned-title = Закреплённое сообщение
chat-pinned-jump = Перейти к закреплённому сообщению
chat-pinned-list = Все закреплённые сообщения

# Пустая история.
chat-empty-title = Пока ничего не отправлено
chat-empty-description = Поставьте курсор в окне сессии, напишите текст и нажмите Enter.

# Сообщение.
chat-secret = ••• { $chars }
chat-expand = Показать полностью
chat-collapse = Свернуть
chat-stopped = Остановлен: { $typed } из { $total }
chat-stopped-reason = Остановлен: { $typed } из { $total }, { $reason }
chat-failed = Ошибка: { $reason }
chat-action-resume = Продолжить набор…
chat-action-resend = Отправить ещё раз
chat-action-copy = Скопировать
chat-action-insert = Вставить в поле ввода
chat-action-pin = Закрепить сообщение
chat-action-unpin = Открепить сообщение
chat-action-delete = Удалить из истории
chat-menu-resume = Продолжить набор…
chat-menu-resend = Отправить ещё раз
chat-menu-copy = Скопировать
chat-menu-insert = Вставить в поле
chat-menu-pin = Закрепить сообщение
chat-menu-unpin = Открепить сообщение
chat-menu-delete = Удалить

# Дата и длительность.
chat-date =
    { $day } { $month ->
        [1] января
        [2] февраля
        [3] марта
        [4] апреля
        [5] мая
        [6] июня
        [7] июля
        [8] августа
        [9] сентября
        [10] октября
        [11] ноября
       *[12] декабря
    } { $year } г.

# Поле ввода.
chat-input-placeholder = Текст для набора
chat-hint = Enter — набрать, { $shift } — новая строка, { $secret } — без сохранения
chat-send = Набрать (Enter)
chat-indent-on = Начальные отступы включены — отключить
chat-indent-off = Начальные отступы отключены — включить

# Полосы над историей.
chat-permissions-title = Нужны разрешения
chat-permission-accessibility = «Универсальный доступ» — без него набор и окна не работают
chat-permission-input-monitoring = «Мониторинг ввода» — без него набор не останавливается нажатием
chat-permissions-request = Запросить
chat-permissions-open = Открыть настройки
chat-dismiss = Скрыть
chat-focusing = Окно выходит вперёд…
chat-typing-progress = { $typed } из { $total }
chat-stop = Стоп
chat-startup-migration-failed = Данные версии 0.1.0 не перенесены: { $message }. Файлы остались как были (копия: { $dir }), изменения этого сеанса не сохраняются.

# Почему нельзя отправить.
chat-block-chat-removed = Запись RDP-сессии удалена
chat-block-typing = Идёт набор
chat-block-showing-session-window = Идёт переход к окну сессии
chat-block-pending-confirmation = Ожидается подтверждение набора длинного текста
chat-block-no-accessibility = Нет разрешения «Универсальный доступ»
chat-block-session-closed = Окно сессии закрыто

# Ошибки.
chat-error-session-changed = Сессия изменилась. Откройте диалог очистки истории заново.
chat-error-session-or-credentials-changed = Сессия или её учётные данные изменились. Откройте диалог удаления заново.
chat-error-not-rdp-file = Выберите файл подключения с расширением .rdp.
chat-error-not-sent = Не отправлено: { $reason }
chat-error-client-not-configured = Добавьте RDP-клиент этой сессии в настройки приложения.
chat-error-saved-device-needs-accessibility = Для запуска сохранённого устройства нужен «Универсальный доступ».
chat-error-device-name-missing = Укажите имя устройства в настройках сессии.
chat-error-connection-file-missing = Выберите файл .rdp в настройках сессии «{ $title }».
chat-error-connection-failed = Не удалось подключиться к «{ $title }»: { $reason }
chat-error-window-not-appeared = Окно «{ $title }» пока не появилось. Проверьте подключение в RDP-клиенте.
chat-error-window-ambiguous = Несколько окон с названием «{ $title }». Откройте нужное окно вручную.
chat-error-window-unavailable = Не удалось найти окно «{ $title }». Откройте его вручную.
chat-error-window-focus-failed = Окно не вышло вперёд
chat-error-no-front-application = Не удалось определить окно, куда набирать
chat-error-no-target-window = Набор отменён: сочетание нажато не в окне сессии, вернуть это окно нельзя
chat-error-typing-failed = Набор не удался: { $reason }
chat-error-resume-stale = Сессия или сообщение изменились. Проверьте остаток текста заново.

# Причины, почему не удалось запустить подключение.
chat-launch-unsupported = запуск не поддерживается на этой ОС
chat-launch-client-not-installed = клиент не установлен: { $client }
chat-launch-devices-unavailable = список сохранённых устройств недоступен
chat-launch-device-not-found = устройство не найдено: { $name }
chat-launch-device-ambiguous = устройство неоднозначно: { $name }
chat-launch-failed = запуск не удался: { $message }

# Учётные данные.
credential-error-unavailable = Учётные данные недоступны на этой системе.
credential-error-locked = Откройте доступ к учётным данным кнопкой с ключом.
credential-error-editor-in-use = Сохраните или закройте открытое окно настройки учётных данных.
credential-error-missing-name = Введите название записи.
credential-error-duplicate-name = Названия записей в одной сессии должны различаться.
credential-error-missing-password = Введите пароль для записи «{ $name }».
credential-error-missing-login = Введите логин для записи «{ $name }».
credential-error-control-character = Логин и пароль записи «{ $name }» должны быть однострочными и без табуляции.
credential-error-storage = Хранилище учётных данных недоступно. Проверьте файл данных и Связку ключей macOS.
credential-error-auth = Не удалось подтвердить доступ к учётным данным{ $detail }
chat-error-history-deleted-credentials-kept = История удалена. { $reason }
chat-error-credential-input-stopped = Ввод учётных данных остановлен: { $reason }. Проверьте поля в окне сессии.
