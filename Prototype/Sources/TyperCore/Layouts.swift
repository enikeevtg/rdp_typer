// Раскладки Windows по позициям клавиш.
//
// В режиме Scancode символ на удалённой машине определяет её раскладка,
// поэтому таблицы описывают раскладки Windows, а не macOS. Коды клавиш —
// виртуальные коды macOS (kVK_ANSI_*) той же физической позиции: Windows App
// переводит их в скан-коды PC.

public enum RemoteLayout: String, CaseIterable, Sendable {
    case en
    case ru

    public var other: RemoteLayout { self == .en ? .ru : .en }

    public var title: String { self == .en ? "EN (США)" : "RU (ЙЦУКЕН)" }
}

/// Клавиша и нужен ли Shift.
public struct Key: Equatable, Hashable, Sendable {
    public let code: UInt16
    public let shift: Bool

    public init(code: UInt16, shift: Bool = false) {
        self.code = code
        self.shift = shift
    }
}

public enum KeyCode {
    public static let returnKey: UInt16 = 36
    public static let tab: UInt16 = 48
    public static let space: UInt16 = 49
    /// `` ` `` на ANSI; на ISO-клавиатуре Mac — клавиша у левого Shift.
    public static let grave: UInt16 = 50
    /// § на ISO-клавиатуре Mac — слева от 1.
    public static let isoSection: UInt16 = 10
    public static let shift: UInt16 = 56
    public static let option: UInt16 = 58
    public static let control: UInt16 = 59
    public static let command: UInt16 = 55
    public static let u: UInt16 = 32
    public static let k: UInt16 = 40
    /// Цифры цифровой клавиатуры 0…9.
    public static let keypad: [UInt16] = [82, 83, 84, 85, 86, 87, 88, 89, 91, 92]
}

public struct LayoutTable: Sendable {
    public let layout: RemoteLayout
    private let keys: [Character: Key]

    public func key(for char: Character) -> Key? { keys[char] }

    public func contains(_ char: Character) -> Bool { keys[char] != nil }

    /// - Parameter graveCode: какой код слать за клавишу `` ` ``/ё —
    ///   `KeyCode.grave` или `KeyCode.isoSection`; что верно, покажет проверка.
    public init(_ layout: RemoteLayout, graveCode: UInt16 = KeyCode.grave) {
        self.layout = layout
        let rows: [([UInt16], String, String)]
        let digitCodes: [UInt16] = [graveCode, 18, 19, 20, 21, 23, 22, 26, 28, 25, 29, 27, 24]
        let topCodes: [UInt16] = [12, 13, 14, 15, 17, 16, 32, 34, 31, 35, 33, 30, 42]
        let homeCodes: [UInt16] = [0, 1, 2, 3, 5, 4, 38, 40, 37, 41, 39]
        let bottomCodes: [UInt16] = [6, 7, 8, 9, 11, 45, 46, 43, 47, 44]
        switch layout {
        case .en:
            rows = [
                (digitCodes, "`1234567890-=", "~!@#$%^&*()_+"),
                (topCodes, "qwertyuiop[]\\", "QWERTYUIOP{}|"),
                (homeCodes, "asdfghjkl;'", "ASDFGHJKL:\""),
                (bottomCodes, "zxcvbnm,./", "ZXCVBNM<>?"),
            ]
        case .ru:
            rows = [
                (digitCodes, "ё1234567890-=", "Ё!\"№;%:?*()_+"),
                (topCodes, "йцукенгшщзхъ\\", "ЙЦУКЕНГШЩЗХЪ/"),
                (homeCodes, "фывапролджэ", "ФЫВАПРОЛДЖЭ"),
                (bottomCodes, "ячсмитьбю.", "ЯЧСМИТЬБЮ,"),
            ]
        }
        var keys: [Character: Key] = [" ": Key(code: KeyCode.space)]
        for (codes, plain, shifted) in rows {
            precondition(codes.count == plain.count && codes.count == shifted.count)
            for (code, char) in zip(codes, plain) { keys[char] = Key(code: code) }
            for (code, char) in zip(codes, shifted) { keys[char] = Key(code: code, shift: true) }
        }
        self.keys = keys
    }
}

/// Alt-коды Windows (Alt + 0nnn на цифровой клавиатуре). Только символы с
/// одинаковым кодом в cp1251 и cp1252: Alt-код берётся из кодовой страницы
/// текущего языка ввода, а он у нас то английский, то русский.
public let altCodes: [Character: String] = [
    "—": "0151", "–": "0150", "«": "0171", "»": "0187", "…": "0133",
    "\u{00A0}": "0160", "©": "0169", "®": "0174", "™": "0153", "°": "0176",
    "±": "0177", "§": "0167", "“": "0147", "”": "0148", "„": "0132",
    "‘": "0145", "’": "0146", "•": "0149", "¶": "0182", "µ": "0181",
    "·": "0183",
]

/// Замены для того, что не набирается ни клавишей, ни Alt-кодом.
public let replacements: [Character: String] = [
    "—": "-", "–": "-", "−": "-", "«": "\"", "»": "\"", "„": "\"",
    "“": "\"", "”": "\"", "‘": "'", "’": "'", "…": "...",
    "\u{00A0}": " ", "\u{2009}": " ", "\u{202F}": " ", "•": "*", "×": "x",
]
