// Чат: история отправленного и поле ввода.

import SwiftUI
import TyperKit

struct ChatView: View {
    let model: AppModel
    let row: ChatRow
    @State private var showsSettings = false

    var body: some View {
        VStack(spacing: 0) {
            HistoryView(model: model, row: row)
            Divider()
            InputBar(model: model, row: row)
        }
        .navigationTitle(row.chat.title.isEmpty ? "Без заголовка" : row.chat.title)
        .navigationSubtitle(model.clientName(for: row.chat.clientBundleID))
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    showsSettings = true
                } label: {
                    Label("Настройки чата", systemImage: "gearshape")
                }
                .help("Настройки чата")
            }
        }
        .sheet(isPresented: $showsSettings) {
            ChatSettingsSheet(model: model, chatID: row.id)
        }
    }
}

// MARK: История

struct HistoryView: View {
    let model: AppModel
    let row: ChatRow

    var body: some View {
        let messages = row.chat.messages
        if messages.isEmpty {
            ContentUnavailableView(
                "Пока ничего не отправлено",
                systemImage: "text.bubble",
                description: Text("Поставьте курсор в окне сессии, напишите текст и нажмите ⌘Enter.")
            )
            .frame(maxHeight: .infinity)
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .trailing, spacing: 12) {
                        ForEach(messages) { message in
                            MessageBubble(
                                message: message,
                                canResend: model.canSend(chatID: row.id),
                                onResend: { model.resend(messageID: message.id, chatID: row.id) },
                                onInsert: { model.insertIntoField(messageID: message.id, chatID: row.id) },
                                onCopy: { model.copy(messageID: message.id, chatID: row.id) },
                                onDelete: { model.deleteMessage(messageID: message.id, chatID: row.id) }
                            )
                            .id(message.id)
                        }
                    }
                    .padding(16)
                }
                .defaultScrollAnchor(.bottom)
                .onAppear { scrollToLast(proxy) }
                .onChange(of: messages.last?.id) { scrollToLast(proxy) }
            }
        }
    }

    private func scrollToLast(_ proxy: ScrollViewProxy) {
        guard let last = row.chat.messages.last?.id else { return }
        proxy.scrollTo(last, anchor: .bottom)
    }
}

struct MessageBubble: View {
    let message: Message
    let canResend: Bool
    let onResend: () -> Void
    let onInsert: () -> Void
    let onCopy: () -> Void
    let onDelete: () -> Void
    @State private var expanded = false

    /// Длинное сообщение свёрнуто до нескольких строк.
    private static let collapsedLines = 10

    var body: some View {
        HStack(alignment: .center, spacing: 8) {
            Spacer(minLength: 60)
            if !message.isSecret {
                Button(action: onResend) {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.borderless)
                .disabled(!canResend)
                .help("Отправить ещё раз")
            }
            VStack(alignment: .trailing, spacing: 4) {
                bubble
                footer
            }
        }
        .contextMenu {
            if !message.isSecret {
                Button("Вставить в поле", action: onInsert)
                Button("Скопировать", action: onCopy)
                Divider()
            }
            Button("Удалить", role: .destructive, action: onDelete)
        }
    }

    @ViewBuilder
    private var bubble: some View {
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
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(Color.accentColor.opacity(0.16), in: RoundedRectangle(cornerRadius: 12))
    }

    private func isLong(_ text: String) -> Bool {
        text.count > 800 || text.reduce(0) { $1 == "\n" ? $0 + 1 : $0 } >= Self.collapsedLines
    }

    private var footer: some View {
        HStack(spacing: 6) {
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
            if message.source == .clipboard {
                Image(systemName: "doc.on.clipboard")
                    .help("Из буфера обмена по сочетанию")
            }
            Text(Texts.messageTime(message.date))
        }
        .font(.caption)
        .foregroundStyle(.secondary)
    }
}

// MARK: Поле ввода

struct InputBar: View {
    let model: AppModel
    let row: ChatRow
    @FocusState private var focused: Bool

    var body: some View {
        let chatID = row.id
        let draft = Binding(
            get: { model.draft(for: chatID) },
            set: { model.setDraft($0, for: chatID) }
        )
        let locked = model.isSecretLocked(chatID)
        let blockReason = model.sendBlockReason(chatID: chatID)
        let isEmpty = draft.wrappedValue.isEmpty

        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .bottom, spacing: 8) {
                Toggle(isOn: Binding(get: { locked }, set: { model.setSecretLock($0, for: chatID) })) {
                    Image(systemName: locked ? "lock.fill" : "lock.open")
                        .frame(width: 16)
                }
                .toggleStyle(.button)
                .help(locked ? "Следующая отправка — без сохранения в историю" : "Отправить без сохранения в историю")

                ZStack(alignment: .topLeading) {
                    TextEditor(text: draft)
                        .font(.body)
                        .scrollContentBackground(.hidden)
                        .focused($focused)
                    if isEmpty {
                        Text("Текст для набора")
                            .foregroundStyle(.tertiary)
                            .padding(.leading, 5)
                            .allowsHitTesting(false)
                    }
                }
                .padding(6)
                .frame(height: 96)
                .background(.background, in: RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))

                VStack(spacing: 6) {
                    Button {
                        model.send(chatID: chatID, secret: false)
                    } label: {
                        Image(systemName: "paperplane.fill")
                            .frame(width: 18)
                    }
                    .keyboardShortcut(.return, modifiers: .command)
                    .help(locked ? "Набрать без сохранения (⌘Enter)" : "Набрать (⌘Enter)")
                    // ⌥⌘Enter — без сохранения; кнопка только для сочетания.
                    Button("Без сохранения") { model.send(chatID: chatID, secret: true) }
                        .keyboardShortcut(.return, modifiers: [.command, .option])
                        .frame(width: 0, height: 0)
                        .opacity(0)
                        .accessibilityHidden(true)
                }
                .disabled(blockReason != nil || isEmpty)
            }
            HStack {
                if let blockReason {
                    Label(blockReason, systemImage: "info.circle")
                } else if locked {
                    Label("Следующая отправка не сохранится в истории", systemImage: "lock.fill")
                } else {
                    Text("⌘Enter — набрать, ⌥⌘Enter — без сохранения")
                }
                Spacer()
                if !isEmpty {
                    Text(Texts.characters(draft.wrappedValue.count))
                        .monospacedDigit()
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .padding(10)
        .onAppear { focused = true }
    }
}
