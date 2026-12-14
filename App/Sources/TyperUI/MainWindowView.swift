// Главное окно: слева список чатов, справа выбранный чат.

import AppKit
import SwiftUI
import TyperKit

public struct MainWindowView: View {
    private struct ChatDeletion {
        let chatID: UUID
        let session: CredentialSession
        let credentialCount: Int
    }

    @Bindable private var model: AppModel
    @State private var chatToDelete: ChatDeletion?
    @AppStorage("sidebarCollapsed") private var sidebarCollapsed = false
    @AppStorage("sidebarWidth") private var sidebarWidth = 250.0

    public init(model: AppModel) {
        self.model = model
    }

    public var body: some View {
        let pending = model.pendingConfirmation
        HStack(spacing: 0) {
            Sidebar(
                model: model,
                collapsed: $sidebarCollapsed,
                width: sidebarCollapsed ? Sidebar.collapsedWidth : sidebarWidth,
                onDelete: confirmDeletion
            )
            Divider()
                .overlay {
                    if !sidebarCollapsed {
                        SidebarResizeHandle(width: $sidebarWidth)
                    }
                }
            detail
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Color(nsColor: .textBackgroundColor))
        }
        .frame(minWidth: 640, minHeight: 420)
        .alert(
            pending?.title ?? "",
            isPresented: Binding(
                get: { pending != nil && model.pendingConfirmation?.id == pending?.id },
                set: { if !$0, let pending { model.cancelPendingConfirmation(pending) } }
            ),
            presenting: pending
        ) { confirmation in
            Button("Набрать") { model.confirm(confirmation) }
            Button("Отмена", role: .cancel) { model.cancelPendingConfirmation(confirmation) }
        } message: { _ in
            Text("Текст длиннее \(Texts.characters(model.settings.confirmThreshold)). Курсор в окне сессии должен стоять там, куда набирать.")
        }
        .confirmationDialog(
            "Удалить RDP-сессию «\(chatToDelete?.session.title ?? "")»?",
            isPresented: Binding(get: { chatToDelete != nil }, set: { if !$0 { chatToDelete = nil } }),
            presenting: chatToDelete
        ) { deletion in
            Button("Удалить RDP-сессию", role: .destructive) {
                model.deleteChat(
                    deletion.chatID, expectedSession: deletion.session, expectedCredentialCount: deletion.credentialCount
                )
            }
            Button("Отмена", role: .cancel) {}
        } message: { deletion in
            if deletion.credentialCount > 0 {
                Text("Будут удалены история сообщений и все учётные данные этого заголовка (\(deletion.credentialCount)). Это затронет и одноимённые окна клиента.")
            } else {
                Text("История сообщений будет удалена. Если окно RDP-клиента открыто, сессия снова появится в списке с пустой историей.")
            }
        }
    }

    private func confirmDeletion(_ row: ChatRow) {
        let session = CredentialSession(row.chat)
        chatToDelete = ChatDeletion(chatID: row.id, session: session, credentialCount: model.credentialCount(for: session))
    }

    @ViewBuilder
    private var detail: some View {
        if let row = model.selectedRow {
            ChatView(model: model, row: row)
                .id(row.id)
        } else {
            VStack(spacing: 0) {
                StatusBanners(model: model)
                ContentUnavailableView(
                    "Выберите RDP-сессию",
                    systemImage: "bubble.left"
                )
                .frame(maxHeight: .infinity)
            }
        }
    }
}

// MARK: Боковая колонка

/// Список чатов. Свёрнутая колонка не скрывается, а сужается до кнопок:
/// вверху — развернуть, внизу — настройки приложения.
struct Sidebar: View {
    @Bindable var model: AppModel
    @Binding var collapsed: Bool
    let width: Double
    let onDelete: (ChatRow) -> Void

    static let collapsedWidth = 44.0
    static let widthRange = 190.0...400.0

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                ActionIcon(
                    symbol: "sidebar.left",
                    help: collapsed ? "Показать список RDP-сессий" : "Свернуть список RDP-сессий",
                    size: 15
                ) {
                    withAnimation(.snappy(duration: 0.22)) { collapsed.toggle() }
                }
                if !collapsed {
                    Text("RDP-сессии")
                        .font(.headline)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                }
            }
            .padding(.horizontal, 9)
            .frame(maxWidth: .infinity, alignment: .leading)
            .frame(height: ChromeMetrics.headerHeight)
            Divider()
            if collapsed {
                Spacer(minLength: 0)
            } else {
                ChatListView(model: model, onDelete: onDelete)
                    .frame(maxHeight: .infinity)
                    .transition(.opacity)
            }
            Divider()
            HStack {
                ActionIcon(symbol: "gearshape", help: "Настройки приложения", size: 15) {
                    model.openSettings()
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 9)
            .frame(height: ChromeMetrics.footerHeight)
        }
        .frame(width: width)
        .clipped()
        .background(SidebarMaterial())
    }
}

/// Полупрозрачный фон боковой колонки, как у системных приложений.
private struct SidebarMaterial: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = .sidebar
        view.blendingMode = .behindWindow
        view.state = .followsWindowActiveState
        return view
    }

    func updateNSView(_ view: NSVisualEffectView, context: Context) {}
}

/// Перетаскивание границы колонки меняет её ширину.
private struct SidebarResizeHandle: View {
    @Binding var width: Double
    @State private var startWidth: Double?

    var body: some View {
        Color.clear
            .frame(width: 8)
            .contentShape(Rectangle())
            .pointerStyle(.columnResize)
            .gesture(
                DragGesture(minimumDistance: 1, coordinateSpace: .global)
                    .onChanged { value in
                        let start = startWidth ?? width
                        startWidth = start
                        width = min(max(start + value.translation.width, Sidebar.widthRange.lowerBound),
                                    Sidebar.widthRange.upperBound)
                    }
                    .onEnded { _ in startWidth = nil }
            )
    }
}

// MARK: Список чатов

struct ChatListView: View {
    @Bindable var model: AppModel
    let onDelete: (ChatRow) -> Void

    var body: some View {
        if model.rows.isEmpty {
            ContentUnavailableView {
                Label("Нет открытых сессий", systemImage: "display")
            } description: {
                Text("Подключитесь к компьютеру в \(clientNames) — окно сессии появится здесь.")
            }
        } else {
            List(selection: $model.selectedChatID) {
                // Порядок задаёт хранилище: закреплённые сверху.
                ForEach(model.rows) { item($0) }
            }
            .listStyle(.sidebar)
            .scrollContentBackground(.hidden)
            .contextMenu(forSelectionType: UUID.self) { ids in
                if let id = ids.first, let row = model.row(id) {
                    Button(row.chat.pinned ? "Открепить" : "Закрепить") {
                        model.setPinned(!row.chat.pinned, chatID: id)
                    }
                    Divider()
                    Button("Удалить RDP-сессию…", role: .destructive) { onDelete(row) }
                }
            } primaryAction: { ids in
                if let id = ids.first { model.showSessionWindow(chatID: id) }
            }
        }
    }

    private var clientNames: String {
        let names = model.settings.clients.map(\.name)
        return names.isEmpty ? "RDP-клиенте" : names.joined(separator: ", ")
    }

    private func item(_ row: ChatRow) -> some View {
        ChatRowView(
            row: row, clientName: model.clientName(for: row.chat.clientBundleID),
            onPin: { model.setPinned(!row.chat.pinned, chatID: row.id) },
            onDelete: { onDelete(row) }
        )
    }
}

struct ChatRowView: View {
    let row: ChatRow
    let clientName: String
    let onPin: () -> Void
    let onDelete: () -> Void

    var body: some View {
        let pinTitle = row.chat.pinned ? "Открепить" : "Закрепить"
        HStack(spacing: 4) {
            info
            Spacer(minLength: 0)
            ActionIcon(
                symbol: row.chat.pinned ? "pin.fill" : "pin",
                help: pinTitle,
                size: 11,
                action: onPin
            )
            .accessibilityLabel(pinTitle)
            .foregroundStyle(row.chat.pinned ? Color.accentColor : Color.secondary)
            ActionIcon(symbol: "trash", help: "Удалить RDP-сессию…", size: 11, action: onDelete)
                .accessibilityLabel("Удалить RDP-сессию")
        }
    }

    private var info: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(row.chat.title.isEmpty ? "Без заголовка" : row.chat.title)
                .lineLimit(1)
            HStack(spacing: 4) {
                Text(clientName)
                if !row.isActive {
                    Text("· окно закрыто")
                } else if row.needsVisit {
                    Text("· двойной клик для перехода")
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
            if let issue = model.chatStorageIssue { errorBanner(issue) }
            if let issue = model.settingsStorageIssue { errorBanner(issue) }
            if let error = model.errorMessage { errorBanner(error, dismiss: model.dismissError) }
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

    private func errorBanner(_ message: String, dismiss: (() -> Void)? = nil) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                Text(message)
                    .textSelection(.enabled)
                Spacer()
                if let dismiss {
                    Button(action: dismiss) { Image(systemName: "xmark") }
                        .buttonStyle(.borderless)
                        .help("Скрыть")
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(Color.red.opacity(0.12))
            Divider()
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
