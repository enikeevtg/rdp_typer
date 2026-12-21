// Хранилище чатов: сопоставление с открытыми окнами, порядок списка, история.
// Правила — docs/design.md, разделы «Как пользоваться» и «История».

import Foundation

@MainActor
public final class ChatStore: ChatStoring {
    /// Все чаты в порядке создания.
    public private(set) var chats: [Chat]

    private var file: JSONFile
    public var storageIssue: String? { file.issue }
    /// Окно, к которому чат привязан в этом сеансе. В файл не пишется.
    private var bindings: [UUID: WindowRef] = [:]
    /// Сессия чата по последнему `sync`; нет записи — чат неактивен.
    private var sessions: [UUID: SessionWindow] = [:]
    /// Когда последний раз писали файл из-за одного лишь `lastSeenAt`.
    private var lastTouchSave: Date?
    private var needsSyncSave = false

    /// Чтобы не писать файл при каждом опросе окон, изменение одного
    /// `lastSeenAt` сохраняется не чаще раза в эту паузу, секунд.
    static let touchSaveInterval: TimeInterval = 60

    /// `fileURL` nil — только в памяти. Битый файл переименовывается в
    /// `<имя>.broken`, список начинается пустым.
    public init(fileURL: URL?) {
        var file = JSONFile(url: fileURL)
        chats = file.load([Chat].self) ?? []
        self.file = file
    }

    // MARK: Список

    public var rows: [ChatRow] {
        chats.sorted(by: Self.isOrderedBefore(active: { self.sessions[$0.id] != nil }))
            .map { ChatRow(chat: $0, session: sessions[$0.id]) }
    }

    private static func isOrderedBefore(active: @escaping (Chat) -> Bool) -> (Chat, Chat) -> Bool {
        { a, b in
            if a.pinned != b.pinned { return a.pinned }
            let activeA = active(a), activeB = active(b)
            if activeA != activeB { return activeA }
            switch (a.lastSentAt, b.lastSentAt) {
            case let (x?, y?) where x != y: return x > y
            case (.some, .none): return true
            case (.none, .some): return false
            default: break
            }
            switch a.title.localizedStandardCompare(b.title) {
            case .orderedAscending: return true
            case .orderedDescending: return false
            case .orderedSame: return a.id.uuidString < b.id.uuidString
            }
        }
    }

    public func row(for session: SessionWindow) -> ChatRow? {
        let active = chats.filter { sessions[$0.id] != nil }
        if let window = session.window,
            let chat = active.first(where: { sessions[$0.id]?.window == window })
        {
            return ChatRow(chat: chat, session: sessions[chat.id])
        }
        let chat = active.first {
            // Чат, привязанный к другому окну, чужой, даже если заголовки совпали.
            $0.clientBundleID == session.clientBundleID && $0.title == session.title
                && (session.window == nil || sessions[$0.id]?.window == nil)
        }
        return chat.map { ChatRow(chat: $0, session: sessions[$0.id]) }
    }

    // MARK: Сведение с окнами

    public func sync(
        sessions open: [SessionWindow], settings: GlobalSettings, now: Date, retaining: Set<CredentialSession>,
        preferring: Set<UUID>
    ) {
        let before = chats
        // Настройки новых чатов берутся по состоянию до этого sync: после него
        // у всех активных lastSeenAt одинаков и «последнего» не выбрать.
        let snapshot = chats
        var claimed: [UUID: SessionWindow] = [:]
        var matched = Set<Int>()

        // 1. Окно, к которому чат уже привязан; заголовок мог измениться.
        for (i, session) in open.enumerated() {
            guard let window = session.window,
                let index = chats.firstIndex(where: { bindings[$0.id] == window && claimed[$0.id] == nil })
            else { continue }
            claimed[chats[index].id] = session
            matched.insert(i)
            chats[index].title = session.title
        }

        // 2. Тот же клиент и заголовок, чат ещё не занят другой открытой сессией.
        // При запуске файла предпочитаем выбранный чат, если новое окно одно.
        let unmatchedCounts: [CredentialSession: Int] = preferring.isEmpty ? [:] :
            Dictionary(grouping: open.enumerated().filter { !matched.contains($0.offset) }) {
                CredentialSession(clientBundleID: $0.element.clientBundleID, title: $0.element.title)
            }.mapValues(\.count)
        for (i, session) in open.enumerated() where !matched.contains(i) {
            func matches(_ chat: Chat) -> Bool {
                claimed[chat.id] == nil && chat.clientBundleID == session.clientBundleID && chat.title == session.title
            }
            let identity = CredentialSession(clientBundleID: session.clientBundleID, title: session.title)
            let preferred = unmatchedCounts[identity] == 1 ? chats.indices.filter {
                preferring.contains(chats[$0].id) && matches(chats[$0])
            } : []
            let index = preferred.count == 1 ? preferred.first : chats.firstIndex(where: matches)
            guard let index else { continue }
            claimed[chats[index].id] = session
            matched.insert(i)
        }

        // 3. Новый чат: настройки последнего чата клиента или по умолчанию.
        for (i, session) in open.enumerated() where !matched.contains(i) {
            let chat = Chat(
                clientBundleID: session.clientBundleID,
                title: session.title,
                settings: Self.inheritedSettings(for: session.clientBundleID, in: snapshot, defaults: settings),
                lastSeenAt: now
            )
            chats.append(chat)
            claimed[chat.id] = session
        }

        for index in chats.indices where claimed[chats[index].id] != nil {
            chats[index].lastSeenAt = now
        }

        // Привязки и сессии — только у открытых окон.
        bindings = claimed.compactMapValues(\.window)
        sessions = claimed

        // У сессии с учётными данными или привязанным подключением очищается старая история, а чат остаётся.
        let limit = TimeInterval(settings.inactiveChatDays) * 86_400
        chats = chats.compactMap { chat in
            guard claimed[chat.id] == nil else { return chat }
            let expired = now.timeIntervalSince(chat.lastSeenAt) > limit
            guard retaining.contains(CredentialSession(chat)) || chat.hasConnectionBinding else {
                return (chat.messages.isEmpty && !chat.retainsEmptyHistory) || expired ? nil : chat
            }
            guard expired else { return chat }
            var retained = chat
            retained.messages.removeAll()
            retained.lastSentAt = nil
            return retained
        }
        // Заголовок открытого чата мог измениться. Записи старого заголовка
        // остаются доступны из списка, пока такое окно не появится снова.
        let missing = retaining.subtracting(chats.map(CredentialSession.init)).sorted {
            ($0.clientBundleID, $0.title) < ($1.clientBundleID, $1.title)
        }
        for session in missing {
            chats.append(Chat(
                clientBundleID: session.clientBundleID, title: session.title,
                settings: Self.inheritedSettings(for: session.clientBundleID, in: snapshot, defaults: settings),
                lastSeenAt: now
            ))
        }

        persistAfterSync(before: before, now: now)
    }

    /// Настройки последнего по `max(lastSentAt, lastSeenAt)` чата клиента. При
    /// равенстве — тот, у кого позже отправка, затем позже созданный.
    private static func inheritedSettings(
        for client: String, in chats: [Chat], defaults: GlobalSettings
    ) -> ChatSettings {
        func key(_ chat: Chat) -> Date { max(chat.lastSentAt ?? .distantPast, chat.lastSeenAt) }
        var best: Chat?
        for chat in chats where chat.clientBundleID == client {
            guard let current = best else { best = chat; continue }
            let (a, b) = (key(chat), key(current))
            if a > b || (a == b && (chat.lastSentAt ?? .distantPast) >= (current.lastSentAt ?? .distantPast)) {
                best = chat
            }
        }
        return best?.settings ?? defaults.defaultChatSettings
    }

    private func persistAfterSync(before: [Chat], now: Date) {
        guard file.url != nil, needsSyncSave || before != chats else { return }
        func stripped(_ list: [Chat]) -> [Chat] {
            list.map {
                var chat = $0
                chat.lastSeenAt = .distantPast
                return chat
            }
        }
        let touchDue = lastTouchSave.map { now.timeIntervalSince($0) >= Self.touchSaveInterval } ?? true
        guard needsSyncSave || touchDue || stripped(before) != stripped(chats) else { return }
        // Список окон живёт независимо от диска. Повторяем запись при следующей синхронизации.
        needsSyncSave = !file.save(chats)
        if !needsSyncSave { lastTouchSave = now }
    }

    // MARK: Изменения

    @discardableResult
    public func append(_ message: Message, to chatID: UUID, limit: Int, now: Date) -> Bool {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return false }
        var next = chats
        next[index].messages.append(message)
        trimHistory(&next[index].messages, limit: limit)
        next[index].lastSentAt = message.date
        next[index].lastSeenAt = now
        return commit(next)
    }

    public func recordResend(
        _ result: DeliveryResult, messageID: UUID, chatID: UUID, now: Date, stoppedSettings: ChatSettings?
    ) {
        guard let chatIndex = chats.firstIndex(where: { $0.id == chatID }),
            let messageIndex = chats[chatIndex].messages.firstIndex(where: { $0.id == messageID })
        else { return }
        var next = chats
        next[chatIndex].messages[messageIndex].result = result
        next[chatIndex].messages[messageIndex].stoppedSettings = stoppedSettings
        if result == .finished {
            next[chatIndex].messages[messageIndex].sendCount += 1
        }
        next[chatIndex].lastSentAt = now
        next[chatIndex].lastSeenAt = now
        commit(next)
    }

    public func setMessagePinnedAt(_ date: Date?, messageID: UUID, chatID: UUID, limit: Int) {
        guard let chatIndex = chats.firstIndex(where: { $0.id == chatID }),
            let messageIndex = chats[chatIndex].messages.firstIndex(where: { $0.id == messageID }),
            chats[chatIndex].messages[messageIndex].isPinned != (date != nil)
        else { return }
        var next = chats
        next[chatIndex].messages[messageIndex].pinnedAt = date
        if date == nil { trimHistory(&next[chatIndex].messages, limit: limit) }
        commit(next)
    }

    private func trimHistory(_ messages: inout [Message], limit: Int) {
        var excess = messages.count(where: { !$0.isPinned }) - max(limit, 1)
        guard excess > 0 else { return }
        messages.removeAll { message in
            guard excess > 0, !message.isPinned else { return false }
            excess -= 1
            return true
        }
    }

    public func deleteMessage(_ messageID: UUID, in chatID: UUID) {
        guard let index = chats.firstIndex(where: { $0.id == chatID }),
            chats[index].messages.contains(where: { $0.id == messageID })
        else { return }
        var next = chats
        next[index].messages.removeAll { $0.id == messageID }
        commit(next)
    }

    @discardableResult
    public func clearHistory(_ chatID: UUID) -> Bool {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return false }
        var next = chats
        next[index].messages.removeAll()
        next[index].lastSentAt = nil
        next[index].retainsEmptyHistory = true
        return commit(next)
    }

    @discardableResult
    public func deleteChat(_ chatID: UUID) -> Bool {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return false }
        var next = chats
        next.remove(at: index)
        guard commit(next) else { return false }
        bindings[chatID] = nil
        sessions[chatID] = nil
        return true
    }

    public func setPinned(_ pinned: Bool, chatID: UUID) {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return }
        var next = chats
        next[index].pinned = pinned
        commit(next)
    }

    public func updateSettings(_ settings: ChatSettings, chatID: UUID) {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return }
        var next = chats
        next[index].settings = settings
        commit(next)
    }

    @discardableResult
    public func updateConnectionFile(_ path: String?, chatID: UUID) -> Bool {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return false }
        var next = chats
        next[index].connectionFilePath = path
        next[index].connectionMethod = .file
        return commit(next)
    }

    @discardableResult
    public func updateConnectionMethod(_ method: ConnectionMethod, deviceName: String?, chatID: UUID) -> Bool {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return false }
        var next = chats
        next[index].connectionMethod = method
        if method == .savedDevice {
            next[index].connectionDeviceName = deviceName
        }
        return commit(next)
    }

    @discardableResult
    private func commit(_ next: [Chat]) -> Bool {
        guard file.save(next) else { return false }
        chats = next
        needsSyncSave = false
        return true
    }
}
