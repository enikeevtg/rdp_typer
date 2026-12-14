// Чат: шапка, история отправленного и поле ввода.

import SwiftUI
import TyperKit

/// Высота верхних полос: шапки чата и строки над списком чатов — чтобы их
/// разделители шли одной линией.
enum ChromeMetrics {
    static let headerHeight: CGFloat = 52
    static let footerHeight: CGFloat = 40
}

struct ChatView: View {
    let model: AppModel
    let row: ChatRow
    @State private var showsSettings = false

    var body: some View {
        VStack(spacing: 0) {
            ChatHeader(model: model, row: row, onSettings: { showsSettings = true })
            Divider()
            StatusBanners(model: model)
            HistoryView(model: model, row: row)
            Divider()
            InputBar(model: model, row: row)
        }
        .sheet(isPresented: $showsSettings) {
            ChatSettingsSheet(model: model, chatID: row.id)
        }
    }
}

// MARK: Шапка

struct ChatHeader: View {
    let model: AppModel
    let row: ChatRow
    let onSettings: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(row.chat.title.isEmpty ? "Без заголовка" : row.chat.title)
                        .font(.headline)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if row.chat.pinned {
                        Image(systemName: "pin.fill")
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .help("Закреплён")
                    }
                }
                HStack(spacing: 5) {
                    Circle()
                        .fill(status.color)
                        .frame(width: 7, height: 7)
                    Text("\(model.clientName(for: row.chat.clientBundleID)) · \(status.text)")
                        .lineLimit(1)
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            HStack(spacing: 4) {
                ActionIcon(symbol: "macwindow", help: "Показать окно сессии", size: 15) {
                    model.showSessionWindow(chatID: row.id)
                }
                .accessibilityLabel("Показать окно сессии")
                .disabled(!model.canShowSessionWindow(chatID: row.id))

                if let access = model.credentials {
                    let session = CredentialSession(row.chat)
                    CredentialMenu(
                        model: model, chatID: row.id, session: session,
                        isUnlocked: access.isUnlocked, isAuthenticating: access.isAuthenticating
                    )
                    .frame(width: 27, height: 27)
                    .id(session)
                }

                ActionIcon(
                    symbol: "slider.horizontal.3", help: "Настройки RDP-сессии", size: 15, action: onSettings
                )
                .accessibilityLabel("Настройки RDP-сессии")
            }
        }
        .padding(.horizontal, 16)
        .frame(height: ChromeMetrics.headerHeight)
    }

    private var status: (text: String, color: Color) {
        if !row.isActive { return ("окно закрыто", .gray) }
        if row.needsVisit { return ("окно найдено по заголовку", .orange) }
        return ("окно открыто", .green)
    }
}

// MARK: История

struct HistoryView: View {
    let model: AppModel
    let row: ChatRow

    var body: some View {
        let messages = row.chat.messages
        let calendar = Calendar.current
        if messages.isEmpty {
            ContentUnavailableView(
                "Пока ничего не отправлено",
                systemImage: "text.bubble",
                description: Text("Поставьте курсор в окне сессии, напишите текст и нажмите Enter.")
            )
            .frame(maxHeight: .infinity)
        } else {
            ScrollViewReader { proxy in
                VStack(spacing: 0) {
                    let pinned = messages.reversed().filter(\.isPinned)
                    if !pinned.isEmpty {
                        PinnedMessagesBar(messages: pinned) { messageID in
                            withAnimation(.easeInOut(duration: 0.25)) {
                                proxy.scrollTo(messageID, anchor: .center)
                            }
                        }
                        Divider()
                    }
                    ScrollView {
                        LazyVStack(spacing: 12) {
                            ForEach(messages.enumerated(), id: \.element.id) { index, message in
                                VStack(spacing: 12) {
                                    if index == 0 || !calendar.isDate(message.date, inSameDayAs: messages[index - 1].date) {
                                        Text(Texts.messageDate(message.date, calendar: calendar))
                                            .font(.caption.weight(.medium))
                                            .foregroundStyle(.secondary)
                                            .padding(.horizontal, 11)
                                            .padding(.vertical, 4)
                                            .background(.quaternary, in: Capsule())
                                            .frame(maxWidth: .infinity)
                                            .accessibilityAddTraits(.isHeader)
                                    }
                                    messageBubble(message)
                                }
                                .id(message.id)
                            }
                        }
                        .padding(16)
                    }
                    .defaultScrollAnchor(.bottom)
                    .clipped()
                    .onAppear { scrollToLast(proxy) }
                    .onChange(of: messages.last?.id) { scrollToLast(proxy) }
                }
            }
        }
    }

    private func messageBubble(_ message: Message) -> some View {
        MessageBubble(
            message: message,
            canResend: model.canSend(chatID: row.id),
            onResend: { model.resend(messageID: message.id, chatID: row.id) },
            onInsert: { model.insertIntoField(messageID: message.id, chatID: row.id) },
            onCopy: { model.copy(messageID: message.id, chatID: row.id) },
            onTogglePin: { model.setMessagePinned(!message.isPinned, messageID: message.id, chatID: row.id) },
            onDelete: { model.deleteMessage(messageID: message.id, chatID: row.id) }
        )
    }

    private func scrollToLast(_ proxy: ScrollViewProxy) {
        guard let last = row.chat.messages.last?.id else { return }
        proxy.scrollTo(last, anchor: .bottom)
    }
}

private struct PinnedMessagesBar: View {
    let messages: [Message]
    let onJump: (UUID) -> Void
    @State private var displayedID: UUID?
    @State private var showsList = false

    var body: some View {
        let index = messages.firstIndex { $0.id == displayedID } ?? 0
        HStack(spacing: 12) {
            Button {
                jump(to: index)
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: "pin.fill")
                        .foregroundStyle(Color.accentColor)
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Закреплённое сообщение")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(Color.accentColor)
                        Text(preview(messages[index]))
                            .font(.callout)
                            .lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Перейти к закреплённому сообщению")

            if messages.count > 1 {
                ActionIcon(symbol: "list.bullet", help: "Все закреплённые сообщения", size: 15) {
                    showsList.toggle()
                }
                .accessibilityLabel("Все закреплённые сообщения")
                .popover(isPresented: $showsList, arrowEdge: .bottom) {
                    pinnedList
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 7)
        .background(Color.accentColor.opacity(0.06))
    }

    private var pinnedList: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Закреплённые сообщения")
                .font(.headline)
                .padding(12)
            Divider()
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(messages.enumerated(), id: \.element.id) { index, message in
                        Button {
                            showsList = false
                            jump(to: index)
                        } label: {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(preview(message)).lineLimit(1)
                                Text("\(Texts.messageDate(message.date)), \(Texts.messageTime(message.date))")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 12)
                            .frame(height: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .frame(height: CGFloat(min(messages.count, 6)) * 44)
        }
        .frame(width: 300)
    }

    private func jump(to index: Int) {
        onJump(messages[index].id)
        displayedID = messages[(index + 1) % messages.count].id
    }

    private func preview(_ message: Message) -> String {
        guard let text = message.text else { return Texts.secret(length: message.length) }
        let preview = text.prefix(160).split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return preview.isEmpty ? Texts.characters(message.length) : preview
    }
}

struct MessageBubble: View {
    let message: Message
    let canResend: Bool
    let onResend: () -> Void
    let onInsert: () -> Void
    let onCopy: () -> Void
    let onTogglePin: () -> Void
    let onDelete: () -> Void
    @State private var expanded = false
    @State private var copied = false

    /// Длинное сообщение свёрнуто до нескольких строк.
    private static let collapsedLines = 10
    private var pinTitle: String { message.isPinned ? "Открепить сообщение" : "Закрепить сообщение" }

    var body: some View {
        VStack(alignment: .trailing, spacing: 4) {
            HStack(spacing: 0) {
                Spacer(minLength: 60)
                bubble
            }
            HStack(spacing: 8) {
                deliveryStatus
                actions
                    .padding(.trailing, -6)
            }
        }
        .contextMenu {
            if message.canReuseText {
                Button("Отправить ещё раз", action: onResend)
                    .disabled(!canResend)
                Button("Скопировать", action: copy)
                Button("Вставить в поле", action: onInsert)
                Divider()
            }
            Button(
                pinTitle,
                systemImage: message.isPinned ? "pin.slash" : "pin",
                action: onTogglePin
            )
            Button("Удалить", role: .destructive, action: onDelete)
        }
    }

    /// Кнопки под сообщением, у правого края плашки.
    private var actions: some View {
        HStack(spacing: 0) {
            if message.canReuseText {
                ActionIcon(symbol: "arrow.clockwise", help: "Отправить ещё раз", action: onResend)
                    .disabled(!canResend)
                ActionIcon(symbol: copied ? "checkmark" : "doc.on.doc", help: "Скопировать", action: copy)
                ActionIcon(symbol: "text.insert", help: "Вставить в поле ввода", action: onInsert)
            }
            ActionIcon(symbol: message.isPinned ? "pin.fill" : "pin", help: pinTitle, action: onTogglePin)
                .foregroundStyle(message.isPinned ? Color.accentColor : Color.secondary)
                .accessibilityLabel(Text(pinTitle))
            ActionIcon(symbol: "trash", help: "Удалить из истории", action: onDelete)
        }
    }

    private func copy() {
        onCopy()
        copied = true
        Task {
            try? await Task.sleep(for: .seconds(1.2))
            copied = false
        }
    }

    private var bubble: some View {
        Grid(alignment: .leading, verticalSpacing: 4) {
            GridRow { messageContent }
            GridRow {
                HStack(spacing: 5) {
                    if message.source == .clipboard {
                        Image(systemName: "doc.on.clipboard")
                            .help("Из буфера обмена по сочетанию")
                    }
                    if message.source != .credential {
                        let count = Texts.number(message.sendCount)
                        Text("×\(count)")
                            .monospacedDigit()
                            .help("Успешных отправок: \(count)")
                            .accessibilityLabel(Text("Успешных отправок: \(count)"))
                    }
                    Text(Texts.messageTime(message.date))
                        .monospacedDigit()
                }
                .font(.caption2)
                .foregroundStyle(.secondary)
                .gridCellAnchor(.trailing)
            }
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
        .padding(.bottom, 6)
        .background(
            Color.accentColor.opacity(0.16),
            in: UnevenRoundedRectangle(
                topLeadingRadius: 12, bottomLeadingRadius: 12, bottomTrailingRadius: 0, topTrailingRadius: 12
            )
        )
    }

    private var messageContent: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let text = message.text {
                Text(text)
                    .lineLimit(expanded ? nil : Self.collapsedLines)
                    .textSelection(.enabled)
                if isLong(text) {
                    Button(expanded ? "Свернуть" : "Показать полностью") { expanded.toggle() }
                        .buttonStyle(.link)
                        .font(.caption)
                }
            } else {
                Text(Texts.secret(length: message.length))
                    .foregroundStyle(.secondary)
                    .help("Отправлено без сохранения")
            }
        }
    }

    private func isLong(_ text: String) -> Bool {
        text.count > 800 || text.reduce(0) { $1 == "\n" ? $0 + 1 : $0 } >= Self.collapsedLines
    }

    private var deliveryStatus: some View {
        Group {
            switch message.result {
            case .finished:
                EmptyView()
            case .stopped(let typed, let reason):
                Label(
                    "Остановлен: \(Texts.number(typed)) из \(Texts.number(message.length))"
                        + (reason.isEmpty ? "" : ", \(reason)"),
                    systemImage: "stop.circle"
                )
                .foregroundStyle(.orange)
            case .failed(let reason):
                Label("Ошибка: \(reason)", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            }
        }
        .font(.caption)
    }
}

/// Бесконтурная кнопка-значок.
struct ActionIcon: View {
    let symbol: String
    let help: String
    var size: CGFloat = 12
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: size))
                .frame(width: size + 12, height: size + 12)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .foregroundStyle(.secondary)
        .help(help)
    }
}

// MARK: Поле ввода

struct InputBar: View {
    let model: AppModel
    let row: ChatRow
    @State private var inputSource = InputSourceMonitor()

    var body: some View {
        let chatID = row.id
        let draft = Binding(
            get: { model.draft(for: chatID) },
            set: { model.setDraft($0, for: chatID) }
        )
        let hidden = model.isSecretLocked(chatID)
        let blockReason = model.sendBlockReason(chatID: chatID)
        let isEmpty = draft.wrappedValue.isEmpty

        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .bottom, spacing: 10) {
                ZStack(alignment: .topLeading) {
                    InputTextView(text: draft) { model.send(chatID: chatID, secret: false) }
                    if isEmpty {
                        Text("Текст для набора")
                            .foregroundStyle(.tertiary)
                            .padding(.leading, 5)
                            .padding(.top, InputTextView.verticalInset)
                            .allowsHitTesting(false)
                    }
                }
                .frame(height: 80)

                Button(inputSource.label) { inputSource.selectNext() }
                    .buttonStyle(.borderless)
                    .font(.system(size: 13, weight: .semibold, design: .rounded))
                    .foregroundStyle(.secondary)
                    .frame(height: 30)
                    .help("Раскладка Mac — нажмите, чтобы переключить")

                ActionIcon(
                    symbol: hidden ? "eye.slash" : "eye",
                    help: hidden
                        ? "Следующая отправка — без сохранения в историю"
                        : "Отправить без сохранения в историю",
                    size: 15
                ) {
                    model.setSecretLock(!hidden, for: chatID)
                }
                .foregroundStyle(hidden ? Color.accentColor : Color.secondary)
                .frame(height: 30)

                SendButton {
                    model.send(chatID: chatID, secret: false)
                }

                // ⌥⌘Enter — без сохранения; кнопка только для сочетания.
                Button("Без сохранения") { model.send(chatID: chatID, secret: true) }
                    .keyboardShortcut(.return, modifiers: [.command, .option])
                    .frame(width: 0, height: 0)
                    .opacity(0)
                    .accessibilityHidden(true)
            }
            HStack {
                if let blockReason {
                    Label(blockReason, systemImage: "info.circle")
                } else if hidden {
                    Label("Следующая отправка не сохранится в истории", systemImage: "eye.slash")
                } else {
                    Text("Enter — набрать, ⇧Enter — новая строка, ⌥⌘Enter — без сохранения")
                }
                Spacer()
                if !isEmpty {
                    Text(Texts.characters(draft.wrappedValue.count))
                        .monospacedDigit()
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
        }
        .padding(.horizontal, 14)
        .padding(.top, 10)
        .padding(.bottom, 8)
    }
}

/// Круглая синяя кнопка отправки.
struct SendButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "paperplane.fill")
                .font(.system(size: 13, weight: .semibold))
                .offset(x: -1, y: 1)
                .foregroundStyle(.white)
                .frame(width: 30, height: 30)
                .background(Circle().fill(Color.blue))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .help("Набрать (Enter)")
    }
}
