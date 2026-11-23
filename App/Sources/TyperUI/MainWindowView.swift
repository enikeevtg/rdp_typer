// Главное окно: слева список чатов, справа выбранный чат.

import SwiftUI
import TyperKit

public struct MainWindowView: View {
    @Bindable private var model: AppModel
    @State private var chatToDelete: ChatRow?

    public init(model: AppModel) {
        self.model = model
    }

    public var body: some View {
        NavigationSplitView {
            ChatListView(model: model, onDelete: { chatToDelete = $0 })
                .navigationSplitViewColumnWidth(min: 200, ideal: 250, max: 380)
        } detail: {
            VStack(spacing: 0) {
                StatusBanners(model: model)
                if let row = model.selectedRow {
                    ChatView(model: model, row: row)
                        .id(row.id)
                } else {
                    ContentUnavailableView(
                        "Выберите чат",
                        systemImage: "bubble.left.and.text.bubble.right",
                        description: Text("Каждый чат — окно сессии RDP.")
                    )
                    .frame(maxHeight: .infinity)
                }
            }
        }
        .frame(minWidth: 640, minHeight: 420)
        .alert(
            model.pendingConfirmation?.title ?? "",
            isPresented: Binding(
                get: { model.pendingConfirmation != nil },
                set: { if !$0 { model.cancelPendingConfirmation() } }
            ),
            presenting: model.pendingConfirmation
        ) { confirmation in
            Button("Набрать") { model.confirm(confirmation) }
            Button("Отмена", role: .cancel) { model.cancelPendingConfirmation() }
        } message: { _ in
            Text("Текст длиннее \(Texts.characters(model.settings.confirmThreshold)). Курсор в окне сессии должен стоять там, куда набирать.")
        }
        .confirmationDialog(
            "Удалить чат «\(chatToDelete?.chat.title ?? "")»?",
            isPresented: Binding(get: { chatToDelete != nil }, set: { if !$0 { chatToDelete = nil } }),
            presenting: chatToDelete
        ) { row in
            Button("Удалить чат", role: .destructive) { model.deleteChat(row.id) }
            Button("Отмена", role: .cancel) {}
        } message: { _ in
            Text("История чата удалится. Если окно открыто, чат появится снова, пустым.")
        }
    }
}

// MARK: Список чатов

struct ChatListView: View {
    @Bindable var model: AppModel
    let onDelete: (ChatRow) -> Void

    var body: some View {
        let pinned = model.rows.filter(\.chat.pinned)
        let others = model.rows.filter { !$0.chat.pinned }
        if model.rows.isEmpty {
            ContentUnavailableView {
                Label("Нет открытых сессий", systemImage: "display")
            } description: {
                Text("Подключитесь к компьютеру в \(clientNames) — окно сессии появится здесь.")
            }
        } else {
            List(selection: $model.selectedChatID) {
                if !pinned.isEmpty {
                    Section("Закреплённые") {
                        ForEach(pinned) { item($0) }
                    }
                    Section("Остальные") {
                        ForEach(others) { item($0) }
                    }
                } else {
                    ForEach(others) { item($0) }
                }
            }
        }
    }

    private var clientNames: String {
        let names = model.settings.clients.map(\.name)
        return names.isEmpty ? "RDP-клиенте" : names.joined(separator: ", ")
    }

    private func item(_ row: ChatRow) -> some View {
        ChatRowView(row: row, clientName: model.clientName(for: row.chat.clientBundleID))
            .contextMenu {
                Button(row.chat.pinned ? "Открепить" : "Закрепить") {
                    model.setPinned(!row.chat.pinned, chatID: row.id)
                }
                Divider()
                Button("Удалить чат…", role: .destructive) { onDelete(row) }
            }
    }
}

struct ChatRowView: View {
    let row: ChatRow
    let clientName: String

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(row.chat.title.isEmpty ? "Без заголовка" : row.chat.title)
                .lineLimit(1)
            HStack(spacing: 4) {
                Text(clientName)
                if !row.isActive {
                    Text("· окно закрыто")
                } else if row.needsVisit {
                    Text("· зайдите в окно один раз")
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
        }
        .foregroundStyle(row.isActive ? .primary : .secondary)
        .opacity(row.isActive ? 1 : 0.7)
        .padding(.vertical, 2)
    }
}

// MARK: Баннеры

/// Разрешения, ошибка, ход набора — над чатом.
struct StatusBanners: View {
    let model: AppModel

    var body: some View {
        VStack(spacing: 0) {
            if !model.permissions.allGranted {
                permissionsBanner
                Divider()
            }
            if let error = model.errorMessage {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                    Text(error)
                        .textSelection(.enabled)
                    Spacer()
                    Button {
                        model.dismissError()
                    } label: {
                        Image(systemName: "xmark")
                    }
                    .buttonStyle(.borderless)
                    .help("Скрыть")
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(Color.red.opacity(0.12))
                Divider()
            }
            if model.isTyping {
                HStack(spacing: 10) {
                    if let progress = model.progress {
                        ProgressView(value: Double(progress.typed), total: Double(max(progress.total, 1)))
                        Text("\(Texts.number(progress.typed)) из \(Texts.number(progress.total))")
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                    } else {
                        ProgressView().controlSize(.small)
                        Text("Окно выходит вперёд…")
                            .foregroundStyle(.secondary)
                        Spacer()
                    }
                    Button("Стоп") { model.stop() }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                Divider()
            }
        }
    }

    private var permissionsBanner: some View {
        let state = model.permissions
        var missing: [String] = []
        if !state.accessibility { missing.append("«Универсальный доступ» — без него набор и окна не работают") }
        if !state.inputMonitoring { missing.append("«Мониторинг ввода» — без него набор не останавливается нажатием") }
        return HStack(alignment: .top, spacing: 10) {
            Image(systemName: "lock.shield")
                .font(.title2)
                .foregroundStyle(.orange)
            VStack(alignment: .leading, spacing: 2) {
                Text("Нужны разрешения").font(.headline)
                ForEach(missing, id: \.self) { Text($0).font(.callout).foregroundStyle(.secondary) }
            }
            Spacer()
            Button("Запросить") { model.requestPermissions() }
            Button("Открыть настройки") { model.openPermissionSettings() }
        }
        .padding(12)
        .background(Color.orange.opacity(0.12))
    }
}
