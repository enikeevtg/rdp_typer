// Поля настроек чата: и в листе чата, и в глобальных настройках (значения
// по умолчанию).

import SwiftUI
import TyperKit
import UniformTypeIdentifiers

struct ChatSettingsForm: View {
    @Binding var settings: ChatSettings
    var showsIndentSetting = true

    var body: some View {
        Picker("Перевод строки", selection: $settings.newline) {
            Text("Enter").tag(Newline.enter)
            Text("⇧Enter").tag(Newline.shiftEnter)
        }
        .pickerStyle(.segmented)
        if showsIndentSetting {
            Toggle(isOn: $settings.stripIndent) {
                Text("Без начальных отступов")
                Text("Для редакторов с автоотступом: отступы строк не набираются.")
            }
        }
        PauseStepper(title: "Пауза между символами", value: $settings.delayMs, limit: 500)
        PauseStepper(title: "Удержание клавиши", value: $settings.holdMs, limit: 100)
    }
}

/// Паузы: до 5 мс шаг 1 мс, дальше 5 мс.
struct PauseStepper: View {
    let title: String
    @Binding var value: Int
    let limit: Int

    var body: some View {
        Stepper {
            LabeledContent(title, value: "\(value) мс")
        } onIncrement: {
            value = min(value < 5 ? value + 1 : value + 5, limit)
        } onDecrement: {
            value = max(value <= 5 ? value - 1 : value - 5, 0)
        }
    }
}

/// Лист настроек чата.
struct ChatSettingsSheet: View {
    let model: AppModel
    let chatID: UUID
    @Environment(\.dismiss) private var dismiss
    @State private var choosingConnectionFile = false
    @State private var fileError: String?
    @State private var deviceName = ""

    var body: some View {
        let row = model.row(chatID)
        let settings = Binding(
            get: { model.row(chatID)?.chat.settings ?? ChatSettings() },
            set: { model.updateChatSettings($0, chatID: chatID) }
        )
        VStack(spacing: 0) {
            Form {
                Section {
                    ChatSettingsForm(settings: settings, showsIndentSetting: false)
                } header: {
                    Text(row?.chat.title ?? "RDP-сессия")
                } footer: {
                    Text("Изменения сохраняются сразу.")
                        .foregroundStyle(.secondary)
                }
                Section("Подключение") {
                    if row?.chat.clientBundleID == RDPClient.windowsApp.bundleID {
                        Picker("Способ запуска", selection: Binding(
                            get: { model.row(chatID)?.chat.effectiveConnectionMethod ?? .savedDevice },
                            set: { method in
                                model.updateConnectionMethod(method, deviceName: deviceName, chatID: chatID)
                                fileError = model.chatStorageIssue
                            }
                        )) {
                            Text("Устройство Windows App").tag(ConnectionMethod.savedDevice)
                            Text("Файл .rdp").tag(ConnectionMethod.file)
                        }
                        .pickerStyle(.menu)
                    }
                    if row?.chat.effectiveConnectionMethod == .savedDevice {
                        TextField("Имя устройства", text: $deviceName)
                            .multilineTextAlignment(.trailing)
                            .autocorrectionDisabled()
                            .onSubmit { saveDeviceName() }
                        Text("Введите имя из списка Devices в Windows App. Клиент использует сохранённые в нём учётные данные.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        filePicker(path: row?.chat.connectionFilePath)
                            .disabled(row == nil)
                        Text("Двойной клик по закрытой сессии открывает файл в RDP-клиенте.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    if let fileError {
                        Text(fileError).font(.caption).foregroundStyle(.red)
                    }
                }
            }
            .formStyle(.grouped)
            HStack {
                Spacer()
                Button("Готово") {
                    if model.row(chatID)?.chat.effectiveConnectionMethod == .savedDevice {
                        guard saveDeviceName() else { return }
                    }
                    dismiss()
                }
                    .keyboardShortcut(.defaultAction)
            }
            .padding()
        }
        .frame(width: 480, height: 460)
        .background(SettingsInitialFocus())
        .onAppear { deviceName = model.row(chatID)?.chat.effectiveConnectionDeviceName ?? "" }
        .fileImporter(isPresented: $choosingConnectionFile,
                      allowedContentTypes: [UTType(filenameExtension: "rdp") ?? .data]) { result in
            switch result {
            case .success(let url):
                guard url.pathExtension.lowercased() == "rdp" else {
                    fileError = "Выберите файл с расширением .rdp."
                    return
                }
                model.updateConnectionFile(url, chatID: chatID)
                fileError = model.chatStorageIssue
            case .failure(let error):
                if (error as? CocoaError)?.code != .userCancelled { fileError = error.localizedDescription }
            }
        }
        .onExitCommand { dismiss() }
    }

    @discardableResult
    private func saveDeviceName() -> Bool {
        guard !deviceName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            fileError = "Укажите имя устройства."
            return false
        }
        model.updateConnectionMethod(.savedDevice, deviceName: deviceName, chatID: chatID)
        fileError = model.chatStorageIssue
        return fileError == nil
    }

    private func filePicker(path: String?) -> some View {
        HStack {
            Text("Файл .rdp")
            Spacer(minLength: 0)
            if let path {
                Text(URL(fileURLWithPath: path).lastPathComponent)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .foregroundStyle(.secondary)
                    .help(path)
            } else {
                Text("Не выбран")
                    .foregroundStyle(.secondary)
            }
            Button("Выбрать…") { choosingConnectionFile = true }
            if path != nil {
                ActionIcon(symbol: "xmark.circle", help: "Убрать привязку файла") {
                    model.updateConnectionFile(nil, chatID: chatID)
                    fileError = model.chatStorageIssue
                }
            }
        }
    }
}
