// Поля настроек чата: и в листе чата, и в глобальных настройках (значения
// по умолчанию).

import SwiftUI
import TyperKit

struct ChatSettingsForm: View {
    @Binding var settings: ChatSettings

    var body: some View {
        Picker("Перевод строки", selection: $settings.newline) {
            Text("Enter").tag(Newline.enter)
            Text("⇧Enter").tag(Newline.shiftEnter)
        }
        .pickerStyle(.segmented)
        Toggle(isOn: $settings.stripIndent) {
            Text("Без начальных отступов")
            Text("Для редакторов с автоотступом: отступы строк не набираются.")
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

    var body: some View {
        let row = model.row(chatID)
        let settings = Binding(
            get: { model.row(chatID)?.chat.settings ?? ChatSettings() },
            set: { model.updateChatSettings($0, chatID: chatID) }
        )
        VStack(spacing: 0) {
            Form {
                Section {
                    ChatSettingsForm(settings: settings)
                } header: {
                    Text(row?.chat.title ?? "RDP-сессия")
                } footer: {
                    Text("Изменения сохраняются сразу.")
                        .foregroundStyle(.secondary)
                }
            }
            .formStyle(.grouped)
            HStack {
                Spacer()
                Button("Готово") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
            .padding()
        }
        .frame(width: 420)
        .onExitCommand { dismiss() }
    }
}
