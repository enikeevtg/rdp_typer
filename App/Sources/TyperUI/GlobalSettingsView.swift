// Окно глобальных настроек (сцена Settings). Правки копятся в черновике и
// применяются кнопкой «Сохранить»: при сохранении перерегистрируются
// сочетания и пересобирается список чатов.

import AppKit
import SwiftUI
import TyperKit

public struct GlobalSettingsView: View {
    @Bindable private var model: AppModel
    @State private var draft: GlobalSettings
    @State private var clients: [EditableClient]

    public init(model: AppModel) {
        self.model = model
        _draft = State(initialValue: model.settings)
        _clients = State(initialValue: model.settings.clients.map(EditableClient.init))
    }

    /// Черновик с клиентами из редактора.
    private var edited: GlobalSettings {
        var settings = draft
        settings.clients = clients.map(\.result)
        return settings
    }

    private var hotKeysCollide: Bool {
        draft.hotKeys.typeClipboard == draft.hotKeys.typeClipboardSecret
    }

    public var body: some View {
        VStack(spacing: 0) {
            Form {
                clientsSection
                Section("Настройки нового чата") {
                    ChatSettingsForm(settings: $draft.defaultChatSettings)
                    Text("Для первого чата клиента. Следующие чаты берут настройки последнего чата того же клиента.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                hotKeysSection
                typingSection
                historySection
                Section {
                    Toggle("Открывать при входе в систему", isOn: $draft.launchAtLogin)
                    if let error = model.loginItemError {
                        errorText(error)
                    }
                }
            }
            .formStyle(.grouped)
            Divider()
            HStack {
                if hotKeysCollide {
                    errorText("Сочетания совпадают")
                }
                Spacer()
                Button("Отменить") { reset() }
                    .disabled(edited == model.settings)
                Button("Сохранить") { model.saveSettings(edited) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(edited == model.settings || hotKeysCollide)
            }
            .padding(12)
        }
        .frame(minWidth: 560, idealWidth: 600, minHeight: 520, idealHeight: 680)
        .onChange(of: model.settings) { reset() }
    }

    private func reset() {
        draft = model.settings
        clients = model.settings.clients.map(EditableClient.init)
    }

    private func errorText(_ text: String) -> some View {
        Label(text, systemImage: "exclamationmark.triangle.fill")
            .font(.caption)
            .foregroundStyle(.red)
    }

    // MARK: Клиенты

    private var clientsSection: some View {
        Section {
            if clients.isEmpty {
                Text("Нет клиентов — чатов не будет.")
                    .foregroundStyle(.secondary)
            }
            ForEach($clients) { $client in
                ClientEditor(client: $client) {
                    clients.removeAll { $0.id == client.id }
                }
            }
            Menu("Добавить из запущенных приложений") {
                let apps = runningApplications
                if apps.isEmpty {
                    Text("Нет подходящих приложений")
                }
                ForEach(apps, id: \.bundleID) { app in
                    Button(app.name) {
                        clients.append(EditableClient(RDPClient(
                            bundleID: app.bundleID, name: app.name, serviceWindowTitles: [], hasKeyboardModes: false
                        )))
                    }
                }
            }
        } header: {
            Text("RDP-клиенты")
        } footer: {
            Text("Окна сессий этих приложений становятся чатами. Служебные окна (список подключений, настройки) — не чаты.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    /// Обычные запущенные приложения, которых ещё нет в списке.
    private var runningApplications: [(bundleID: String, name: String)] {
        let own = Bundle.main.bundleIdentifier
        let known = Set(clients.map(\.bundleID))
        var seen = Set<String>()
        return NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular }
            .compactMap { app -> (bundleID: String, name: String)? in
                guard let id = app.bundleIdentifier, id != own, !known.contains(id), seen.insert(id).inserted
                else { return nil }
                return (id, app.localizedName ?? id)
            }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    // MARK: Сочетания

    private var hotKeysSection: some View {
        Section("Сочетания") {
            ForEach(HotKeyAction.allCases, id: \.self) { action in
                VStack(alignment: .leading, spacing: 4) {
                    LabeledContent(title(action)) {
                        HotKeyRecorder(hotKey: $draft.hotKeys[action]) { recording in
                            model.isRecordingHotKey = recording
                        }
                    }
                    if let error = model.hotKeyErrors[action] {
                        errorText(error)
                    }
                }
            }
            Text("Набор начнётся, когда отпущены все клавиши сочетания.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private func title(_ action: HotKeyAction) -> String {
        switch action {
        case .typeClipboard: "Набрать буфер обмена"
        case .typeClipboardSecret: "То же без сохранения в историю"
        }
    }

    // MARK: Набор и история

    private var typingSection: some View {
        Section("Набор") {
            Toggle(isOn: $draft.switchKeyboardMode) {
                Text("Переключать режим Windows App")
                Text("Перед набором включать Unicode, после — вернуть Scancode.")
            }
            Stepper(value: $draft.confirmThreshold, in: 100...1_000_000, step: 500) {
                LabeledContent("Подтверждать текст длиннее", value: Texts.characters(draft.confirmThreshold))
            }
        }
    }

    private var historySection: some View {
        Section("История") {
            Stepper(value: $draft.historyLimit, in: 1...200) {
                LabeledContent("Хранить сообщений на чат", value: Texts.number(draft.historyLimit))
            }
            Stepper(value: $draft.inactiveChatDays, in: 1...365) {
                LabeledContent(
                    "Удалять закрытые чаты через",
                    value: "\(draft.inactiveChatDays) \(Texts.plural(draft.inactiveChatDays, "день", "дня", "дней"))"
                )
            }
        }
    }
}

/// Клиент в редакторе: свой номер строки (bundle id правится) и текст
/// служебных заголовков как набран.
struct EditableClient: Identifiable {
    let id = UUID()
    var bundleID: String
    var name: String
    var titlesText: String
    var hasKeyboardModes: Bool

    init(_ client: RDPClient) {
        bundleID = client.bundleID
        name = client.name
        titlesText = client.serviceWindowTitles.joined(separator: ", ")
        hasKeyboardModes = client.hasKeyboardModes
    }

    var result: RDPClient {
        RDPClient(
            bundleID: bundleID.trimmingCharacters(in: .whitespaces),
            name: name.trimmingCharacters(in: .whitespaces),
            serviceWindowTitles: titlesText.split(separator: ",")
                .map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.isEmpty },
            hasKeyboardModes: hasKeyboardModes
        )
    }
}

struct ClientEditor: View {
    @Binding var client: EditableClient
    let onDelete: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                TextField("Название", text: $client.name)
                    .font(.headline)
                Button(role: .destructive, action: onDelete) {
                    Image(systemName: "trash")
                }
                .buttonStyle(.borderless)
                .help("Удалить клиента")
            }
            TextField("Bundle ID", text: $client.bundleID)
                .font(.system(.body, design: .monospaced))
            TextField("Служебные окна, через запятую", text: $client.titlesText)
            Toggle("Есть режимы клавиатуры (Unicode/Scancode)", isOn: $client.hasKeyboardModes)
        }
        .padding(.vertical, 4)
    }
}
