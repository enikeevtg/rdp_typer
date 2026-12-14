import AppKit
import SwiftUI
import TyperKit

struct CredentialMenu: NSViewRepresentable {
    let model: AppModel
    let chatID: UUID
    let session: CredentialSession
    let isUnlocked: Bool
    let isAuthenticating: Bool

    private static let keyImage: NSImage? = {
        guard let symbol = NSImage(systemSymbolName: "key", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 16, weight: .regular))
        else { return nil }
        let size = symbol.size
        let side = ceil((size.width + size.height) / sqrt(2))
        let image = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
            NSGraphicsContext.saveGraphicsState()
            defer { NSGraphicsContext.restoreGraphicsState() }
            let transform = NSAffineTransform()
            transform.translateX(by: rect.midX, yBy: rect.midY)
            transform.rotate(byDegrees: -45)
            transform.concat()
            symbol.draw(
                in: NSRect(x: -size.width / 2, y: -size.height / 2, width: size.width, height: size.height),
                from: .zero, operation: .sourceOver, fraction: 1
            )
            return true
        }
        image.isTemplate = true
        return image
    }()

    func makeCoordinator() -> Coordinator {
        Coordinator(model: model, chatID: chatID, session: session)
    }

    func makeNSView(context: Context) -> NSButton {
        let button = NSButton(title: "", target: context.coordinator, action: #selector(Coordinator.open(_:)))
        button.image = Self.keyImage
        button.imagePosition = .imageOnly
        button.imageScaling = .scaleProportionallyDown
        button.isBordered = false
        button.toolTip = "Учётные данные"
        button.setAccessibilityLabel("Учётные данные")
        button.setAccessibilityRole(.popUpButton)
        return button
    }

    func updateNSView(_ button: NSButton, context: Context) {
        button.isEnabled = !isAuthenticating
        if !isUnlocked { context.coordinator.menu?.cancelTracking() }
    }

    static func dismantleNSView(_ button: NSButton, coordinator: Coordinator) {
        coordinator.request?.cancel()
        coordinator.menu?.cancelTracking()
    }

    @MainActor
    final class Coordinator: NSObject {
        private let model: AppModel
        private let chatID: UUID
        private let session: CredentialSession
        var request: Task<Void, Never>?
        var menu: NSMenu?
        private var selection: Selection?

        private enum Selection {
            case credential(UUID)
            case settings
        }

        init(model: AppModel, chatID: UUID, session: CredentialSession) {
            self.model = model
            self.chatID = chatID
            self.session = session
        }

        @objc func open(_ button: NSButton) {
            guard request == nil else { return }
            request = Task { [weak self, weak button] in
                guard let self else { return }
                defer { request = nil }
                guard await model.unlockCredentials(), !Task.isCancelled,
                      let button, let window = button.window, window.isVisible, !window.isMiniaturized,
                      let choices = model.credentialChoices(for: session)
                else { return }
                show(choices, under: button)
            }
        }

        private func show(_ choices: [CredentialChoice], under button: NSButton) {
            let menu = NSMenu()
            menu.autoenablesItems = false
            let canSend = model.canSend(chatID: chatID)
            for choice in choices {
                let item = NSMenuItem(title: choice.name, action: #selector(choose(_:)), keyEquivalent: "")
                item.target = self
                item.representedObject = choice.id
                item.isEnabled = canSend
                menu.addItem(item)
            }
            if !choices.isEmpty { menu.addItem(.separator()) }
            let settings = NSMenuItem(title: "Настроить учётные данные…", action: #selector(chooseSettings), keyEquivalent: "")
            settings.target = self
            settings.image = NSImage(systemSymbolName: "slider.horizontal.3", accessibilityDescription: nil)
            menu.addItem(settings)

            self.menu = menu
            selection = nil
            let origin = NSPoint(x: button.bounds.minX, y: button.isFlipped ? button.bounds.maxY : button.bounds.minY)
            let accepted = menu.popUp(positioning: nil, at: origin, in: button)
            self.menu = nil
            guard accepted, model.credentials?.isUnlocked == true else { return }
            switch selection {
            case .credential(let id): model.sendCredential(id, chatID: chatID, session: session)
            case .settings: model.openCredentialSettings(for: session)
            case nil: break
            }
        }

        @objc private func choose(_ item: NSMenuItem) {
            guard let id = item.representedObject as? UUID else { return }
            selection = .credential(id)
        }

        @objc private func chooseSettings() { selection = .settings }
    }
}

public struct CredentialSettingsView: View {
    private let model: AppModel
    @Bindable private var editor: CredentialEditor
    @State private var error: String?

    private static let settingRowHeight: CGFloat = 28
    private static let secretFont = NSFont.monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
    private static let secretTextWidth = ceil(
        (String(repeating: "0", count: 32) as NSString).size(withAttributes: [.font: secretFont]).width
    )

    public init(model: AppModel, editor: CredentialEditor) {
        self.model = model
        self.editor = editor
    }

    public var body: some View {
        Group {
            if model.credentials?.isUnlocked == true {
                HStack(spacing: 0) {
                    sidebar
                    Divider()
                    details
                }
            } else {
                ContentUnavailableView(
                    "Учётные данные заблокированы", systemImage: "lock",
                    description: Text("Нажмите ключ в главном окне RDP Typer, чтобы продолжить.")
                )
            }
        }
        .frame(minWidth: 720, minHeight: 395)
        .onChange(of: editor.selectedID) {
            error = nil
            model.noteCredentialActivity()
        }
    }

    private var sidebar: some View {
        List(selection: $editor.selectedID) {
            ForEach(editor.choices) { choice in
                HStack(spacing: 4) {
                    Text(choice.name)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    ActionIcon(symbol: "trash", help: "Удалить запись «\(choice.name)»") {
                        apply { try model.removeCredential(choice.id, in: editor) }
                    }
                    .accessibilityLabel("Удалить запись «\(choice.name)»")
                }
                .tag(choice.id)
            }
            Button {
                guard model.noteCredentialActivity() else { return }
                error = nil
                editor.startAdding()
            } label: {
                Label("Создать запись", systemImage: "plus")
                    .labelStyle(.iconOnly)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .center)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .help("Создать запись")
        }
        .listStyle(.sidebar)
        .frame(width: 200)
    }

    private var details: some View {
        let selection = editor.selectedRecord
        let initial = selection ?? Credential()
        let record = Binding(
            get: {
                guard let current = editor.selectedRecord, current.id == initial.id else { return initial }
                return current
            },
            set: { updated in
                guard model.noteCredentialActivity() else { return }
                editor.updateSelection(updated)
            }
        )

        return Form {
            Section {
                settingRow("Название") {
                    TextField("", text: record.name)
                        .accessibilityLabel("Название")
                        .autocorrectionDisabled()
                        .textFieldStyle(.plain)
                        .multilineTextAlignment(.trailing)
                        .frame(width: 210)
                }
                settingRow("Логин") {
                    secretField("Логин", text: record.login, showsText: $editor.showsLogin)
                }
                settingRow("Вводить логин") {
                    Toggle("Вводить логин", isOn: record.typesLogin)
                        .toggleStyle(.switch)
                        .labelsHidden()
                }
                settingRow("После логина") {
                    transitionPicker("После логина", selection: record.afterLogin)
                }
                .disabled(selection?.typesLogin != true)
                settingRow("Пароль") {
                    secretField("Пароль", text: record.password, showsText: $editor.showsPassword)
                }
                settingRow("После пароля") {
                    transitionPicker("После пароля", selection: record.afterPassword)
                }
                settingRow("Авторизация") {
                    Picker("Авторизация", selection: .constant(CredentialTransition.enter)) {
                        Text("Enter").tag(CredentialTransition.enter)
                    }
                    .pickerStyle(.menu)
                    .labelsHidden()
                }
                settingRow("Добавлять отметку в историю чата") {
                    Toggle("Добавлять отметку в историю чата", isOn: record.recordsHistory)
                        .toggleStyle(.switch)
                        .labelsHidden()
                }
                HStack {
                    Spacer()
                    Button(selection != nil && !editor.isCreating ? "Применить" : "Добавить") {
                        apply { try model.saveCredentialSelection(in: editor) }
                    }
                    .keyboardShortcut(.defaultAction)
                }
                .frame(height: Self.settingRowHeight)
            } footer: {
                if let error {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
        }
        .formStyle(.grouped)
        .disabled(selection == nil)
        .id(selection?.id)
    }

    private func secretField(_ title: String, text: Binding<String>, showsText: Binding<Bool>) -> some View {
        let visible = showsText.wrappedValue
        let help = "\(visible ? "Скрыть" : "Показать") \(title.lowercased())"
        return HStack(spacing: 4) {
            Group {
                if visible {
                    TextField("", text: text)
                } else {
                    SecureField("", text: text)
                }
            }
            .accessibilityLabel(title)
            .autocorrectionDisabled()
            .font(Font(Self.secretFont))
            .textFieldStyle(.plain)
            .multilineTextAlignment(.trailing)
            .frame(width: Self.secretTextWidth, height: 24)

            ActionIcon(symbol: visible ? "eye.slash" : "eye", help: help) {
                guard model.noteCredentialActivity() else { return }
                showsText.wrappedValue.toggle()
            }
            .accessibilityLabel(help)
        }
        .frame(height: 24)
    }

    private func settingRow<Control: View>(_ title: String, @ViewBuilder control: () -> Control) -> some View {
        HStack(alignment: .center, spacing: 12) {
            Text(title)
                .accessibilityHidden(true)
            Spacer(minLength: 0)
            control()
        }
        .frame(height: Self.settingRowHeight)
    }

    private func transitionPicker(_ title: String, selection: Binding<CredentialTransition>) -> some View {
        Picker(title, selection: selection) {
            Text("Tab").tag(CredentialTransition.tab)
            Text("Enter").tag(CredentialTransition.enter)
            Text("Без нажатия").tag(CredentialTransition.none)
        }
        .pickerStyle(.menu)
        .labelsHidden()
    }

    private func apply(_ action: () throws -> Void) {
        do {
            try action()
            error = nil
        } catch {
            self.error = Texts.credentialError(error)
        }
    }
}
