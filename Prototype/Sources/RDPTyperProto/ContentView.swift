import SwiftUI
import TyperCore

@main
struct RDPTyperProtoApp: App {
    @State private var model = AppModel()

    var body: some Scene {
        Window("RDP Typer — прототип", id: "main") {
            ContentView(model: model)
                .frame(minWidth: 620, minHeight: 760)
        }
    }
}

struct ContentView: View {
    @Bindable var model: AppModel

    var body: some View {
        Form {
            permissionsSection
            Section("Текст") {
                TextEditor(text: $model.text)
                    .font(.system(.body, design: .monospaced))
                    .frame(minHeight: 130)
                previewView
            }
            Section("Способ набора") {
                Picker("Способ", selection: $model.method) {
                    ForEach(TypingMethod.allCases, id: \.self) { Text($0.title) }
                }
                .pickerStyle(.segmented)
                Picker("Перевод строки", selection: $model.newline) {
                    ForEach(Newline.allCases, id: \.self) { Text($0.title) }
                }
                Toggle("Без начальных отступов", isOn: $model.stripIndent)
                Toggle("Переключать режим клавиатуры Windows App перед набором", isOn: $model.autoMode)
                if model.method == .scancode {
                    Picker("Раскладка цели сейчас", selection: $model.startLayout) {
                        ForEach(RemoteLayout.allCases, id: \.self) { Text($0.title) }
                    }
                    Picker("Переключение раскладки", selection: $model.layoutSwitch) {
                        ForEach(LayoutSwitch.allCases, id: \.self) { Text($0.title) }
                    }
                    if model.layoutSwitch == .winSpace {
                        Text("Win приходит с ⌘: если Windows App его не перехватит, ⌘Space откроет Spotlight на Mac.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    Toggle("Alt-коды для символов вне раскладок", isOn: $model.useAltCodes)
                    Toggle("Слать ё/` кодом § (ISO, код 10) вместо ` (код 50)", isOn: $model.graveISO)
                    Picker("Состояние модификаторов у источника", selection: $model.sourceState) {
                        ForEach(SourceState.allCases, id: \.self) { Text($0.title) }
                    }
                }
            }
            Section("Скорость") {
                PauseStepper(title: "Пауза между символами", value: $model.delayMs, limit: 500)
                PauseStepper(title: "Удержание клавиши", value: $model.holdMs, limit: 100)
                if model.method == .scancode {
                    PauseStepper(title: "Пауза после смены раскладки и Alt-кода",
                                 value: $model.switchPauseMs, limit: 1000)
                }
                Stepper("Пауза после активации окна: \(model.activatePauseMs) мс",
                        value: $model.activatePauseMs, in: 100...3000, step: 100)
            }
            Section("Действия") {
                let name = model.target?.localizedName ?? "—"
                HStack {
                    Button("Набрать поле в «\(name)»") { model.typeFieldIntoTarget() }
                        .keyboardShortcut(.defaultAction)
                        .disabled(model.typing || model.target == nil)
                    if model.typing {
                        ProgressView(value: Double(model.typed), total: Double(max(model.total, 1)))
                        Button("Стоп") { model.stop() }
                    }
                }
                HStack {
                    Button("Прочитать режим клавиатуры «\(name)»") { model.readKeyboardMode() }
                    Button("Показать окна «\(name)»") { model.listWindows() }
                }
                .disabled(model.target == nil)
                ForEach(model.hotKeyStatus, id: \.self) { Text($0).font(.caption) }
                Text("Цель — последнее активное приложение до этого окна. Сочетания набирают туда, где курсор сейчас.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section("Окна цели") {
                Button("Закрыть зависшее меню Windows App") { model.rescueWindowsApp() }
                Button("Прочитать меню «Окно» у «\(model.target?.localizedName ?? "—")»") {
                    model.readWindowMenu()
                }
                .disabled(model.target == nil)
                Text("Запомненные окна — те, в которых вы работали, пока открыт прототип:")
                    .font(.caption).foregroundStyle(.secondary)
                ForEach(model.knownWindows) { window in
                    HStack {
                        Text("\(window.id). «\(window.title)»").lineLimit(1)
                        Spacer()
                        Button("Поднять") { model.raise(window) }
                        Button("Набрать поле") { model.typeField(into: window) }
                            .disabled(model.typing)
                    }
                }
            }
            Section("Журнал") {
                if model.log.isEmpty {
                    Text("Пока пусто").foregroundStyle(.secondary)
                }
                ForEach(Array(model.log.enumerated()), id: \.offset) { _, line in
                    Text(line).font(.system(.caption, design: .monospaced)).textSelection(.enabled)
                }
            }
        }
        .formStyle(.grouped)
    }

    private var permissionsSection: some View {
        Section("Разрешения") {
            let p = model.permissions
            LabeledContent("Отправка событий", value: p.post ? "есть" : "нет")
            LabeledContent("Слежение за вводом", value: p.listen ? "есть" : "нет")
            LabeledContent("Универсальный доступ", value: p.accessibility ? "есть" : "нет")
            if !(p.post && p.listen && p.accessibility) {
                Button("Запросить разрешения") { model.requestPermissions() }
            }
        }
    }

    private var previewView: some View {
        let plan = model.preview
        var parts = ["\(plan.charCount) симв., \(plan.steps.count) шагов"]
        if model.method == .scancode { parts.append("переключений раскладки \(plan.layoutSwitches)") }
        return VStack(alignment: .leading, spacing: 4) {
            Text(parts.joined(separator: ", ")).font(.caption)
            ForEach(Array(plan.unusual.enumerated()), id: \.offset) { _, entry in
                Text("«\(display(entry.0))» — \(describe(entry.1))")
                    .font(.caption)
                    .foregroundStyle(entry.1 == .skipped ? .red : .orange)
            }
        }
    }

    private func display(_ char: Character) -> String {
        char == "\u{00A0}" ? "неразрывный пробел" : String(char)
    }

    private func describe(_ route: Route) -> String {
        switch route {
        case .altCode(let code): "Alt+\(code)"
        case .replaced(let with): "замена на «\(with)»"
        case .skipped: "пропуск"
        }
    }
}

/// Паузы: до 5 мс шаг 1 мс, дальше 5 мс.
struct PauseStepper: View {
    let title: String
    @Binding var value: Int
    let limit: Int

    var body: some View {
        Stepper("\(title): \(value) мс") {
            value = min(value < 5 ? value + 1 : value + 5, limit)
        } onDecrement: {
            value = max(value <= 5 ? value - 1 : value - 5, 0)
        }
    }
}
