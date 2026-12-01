// 開発用のビルドの E2E が、WebDriver の口では操作できないネイティブの部分（メニュー・シート・NSOpenPanel・
// ウィンドウの閉じるボタン・メニューのショートカットのキー）を macOS のアクセシビリティの API で操作する小さなツール
// （docs/spec/app.md の「開発用のビルドのテストの口」、docs/adr/2026-11-30-macos-e2e-embedded-webdriver-and-ax.md）。
//
// テストの補助（src-tauri/tests/support/ax.rs）が swiftc でビルドして呼ぶ。1 回の呼び出しで 1 つのことをし、結果を
// JSON で標準出力に出す。待つのは呼ぶ側（条件を満たすまで呼び直す）。失敗したら理由を標準エラーに出して終了コード 1。
//
// 使い方:
//   trusted                          アクセシビリティの許可があるか（{"trusted": true|false}）
//   activate <pid>                   アプリを前面に出す
//   menu <pid> <メニュー>            メニューの項目の一覧（[{title, key, modifiers, enabled}]。区切りは title が ""）
//   press-menu <pid> <メニュー> <項目>  メニューの項目を押す
//   key <pid> <キー>                 キーを押す（例: cmd+s・cmd+shift+g・slash・return。アプリのプロセスに送る）
//   key-global <pid> <キー>          キーを前面のアプリへシステム全体のイベントとして送る（別のプロセスが描く開く画面）
//   type-text <pid> <文字>           文字を実際のキー入力として前面のアプリへ送る（AX で値を入れただけでは、欄の持ち主が
//                                    変更を知らず、確定のボタンが押せないままのことがあるため）
//   windows <pid>                    ウィンドウの一覧（[{title, x, y, width, height}]）
//   dialog <pid>                     シート・ダイアログの文と押せるボタン（{texts, buttons}。なければ null）
//   press-button <pid> <名前>        シート・ダイアログ（なければ前面のウィンドウ）の名前か識別子のボタンを押す
//   set-field <pid> <値>             シート・ダイアログの文字の欄（検索の欄を除き、重なったシートの欄が先）に値を入れ、
//                                    入れた欄を出す（{role, subrole, title, value, identifier, focused}）
//   field <pid>                      set-field が入れる欄（なければ null）
//   confirm-field <pid>              その欄を AXConfirm で確定する（効かなければシートの確定のボタンを押す）
//   tree <pid>                       診断: シート・ダイアログ（なければ前面のウィンドウ）の部品の木（行の配列）
//   close-window <pid>               前面のウィンドウの閉じるボタンを押す

import AppKit
import ApplicationServices
import Foundation

struct Failure: Error, CustomStringConvertible {
    let description: String
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
    exit(1)
}

func output(_ value: Any) {
    guard JSONSerialization.isValidJSONObject(["v": value]),
        let data = try? JSONSerialization.data(withJSONObject: ["v": value], options: [.sortedKeys])
    else { fail("JSON にできない: \(value)") }
    // {"v": ...} の中身だけを出す（null・配列・オブジェクトをそのまま出すため）。
    var text = String(data: data, encoding: .utf8)!
    text.removeFirst("{\"v\":".count)
    text.removeLast()
    print(text)
}

func attribute(_ element: AXUIElement, _ name: String) -> AnyObject? {
    var value: AnyObject?
    let error = AXUIElementCopyAttributeValue(element, name as CFString, &value)
    return error == .success ? value : nil
}

func string(_ element: AXUIElement, _ name: String) -> String? {
    attribute(element, name) as? String
}

func children(_ element: AXUIElement) -> [AXUIElement] {
    (attribute(element, kAXChildrenAttribute) as? [AXUIElement]) ?? []
}

func role(_ element: AXUIElement) -> String {
    string(element, kAXRoleAttribute) ?? ""
}

func press(_ element: AXUIElement) throws {
    let error = AXUIElementPerformAction(element, kAXPressAction as CFString)
    if error != .success { throw Failure(description: "押せない（AXError \(error.rawValue)）") }
}

func app(_ pidText: String) -> AXUIElement {
    guard let pid = pid_t(pidText) else { fail("pid が数でない: \(pidText)") }
    let element = AXUIElementCreateApplication(pid)
    AXUIElementSetMessagingTimeout(element, 3)
    return element
}

func windows(_ app: AXUIElement) -> [AXUIElement] {
    (attribute(app, kAXWindowsAttribute) as? [AXUIElement]) ?? []
}

func frontWindow(_ app: AXUIElement) -> AXUIElement? {
    if let focused = attribute(app, kAXFocusedWindowAttribute) {
        return (focused as! AXUIElement)
    }
    return windows(app).first
}

/// `element` の下（自分を含む）を深さ優先でたどる。深すぎる木はたどらない（WebView の中身を避ける）。
func descendants(_ element: AXUIElement, depth: Int = 0, limit: Int = 12) -> [AXUIElement] {
    if depth > limit { return [] }
    var found = [element]
    // WebView の中身（AXWebArea）はたどらない（数が多く、ネイティブの部品ではない）。
    if role(element) == "AXWebArea" { return found }
    for child in children(element) {
        found += descendants(child, depth: depth + 1, limit: limit)
    }
    return found
}

/// シート（AXSheet）か、ダイアログ（サブロールが AXDialog・AXSystemDialog のウィンドウ）。前面のものから。
func dialogs(_ app: AXUIElement) -> [AXUIElement] {
    var found: [AXUIElement] = []
    var ordered = windows(app)
    if let front = frontWindow(app) {
        ordered.insert(front, at: 0)
    }
    for window in ordered {
        let subrole = string(window, kAXSubroleAttribute) ?? ""
        if subrole == "AXDialog" || subrole == "AXSystemDialog" || role(window) == "AXSheet" {
            found.append(window)
        }
        for child in children(window) where role(child) == "AXSheet" {
            found.append(child)
        }
    }
    return found
}

func menuItems(_ app: AXUIElement, _ menuTitle: String) throws -> [AXUIElement] {
    guard let bar = attribute(app, kAXMenuBarAttribute) else {
        throw Failure(description: "メニューバーが取れない")
    }
    let barItem = children(bar as! AXUIElement).first { string($0, kAXTitleAttribute) == menuTitle }
    guard let barItem else { throw Failure(description: "メニュー「\(menuTitle)」がない") }
    guard let menu = children(barItem).first(where: { role($0) == "AXMenu" }) else {
        throw Failure(description: "メニュー「\(menuTitle)」の中身が取れない")
    }
    return children(menu).filter { role($0) == "AXMenuItem" }
}

/// メニューの項目のショートカットの修飾キー（kAXMenuItemModifier*）を cmd・shift・option・ctrl の並びにする。
func modifierNames(_ flags: Int, hasKey: Bool) -> [String] {
    guard hasKey else { return [] }
    var names: [String] = []
    if flags & 4 != 0 { names.append("ctrl") }
    if flags & 2 != 0 { names.append("option") }
    if flags & 1 != 0 { names.append("shift") }
    if flags & 8 == 0 { names.append("cmd") }
    return names
}

/// US の配列の仮想キーコード。
let keyCodes: [String: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12,
    "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19, "3": 20, "4": 21, "6": 22, "5": 23,
    "9": 25, "7": 26, "8": 28, "0": 29, "o": 31, "u": 32, "i": 34, "p": 35, "l": 37, "j": 38, "k": 40,
    "n": 45, "m": 46, "slash": 44, "return": 36, "tab": 48, "space": 49, "delete": 51, "escape": 53,
]

/// キーを送る。`global` なら前面のアプリへ（システム全体のイベントとして）送る。開く画面の中身は別のプロセスが
/// 描くことがあり（macOS 15）、アプリのプロセスに送ったキーが届かないため。
func postKey(_ pid: pid_t, _ spec: String, global: Bool = false) throws {
    var parts = spec.lowercased().split(separator: "+").map(String.init)
    guard let keyName = parts.popLast(), let code = keyCodes[keyName] else {
        throw Failure(description: "キーが分からない: \(spec)")
    }
    var flags = CGEventFlags()
    for modifier in parts {
        switch modifier {
        case "cmd": flags.insert(.maskCommand)
        case "shift": flags.insert(.maskShift)
        case "option": flags.insert(.maskAlternate)
        case "ctrl": flags.insert(.maskControl)
        default: throw Failure(description: "修飾キーが分からない: \(modifier)")
        }
    }
    let source = CGEventSource(stateID: .hidSystemState)
    for down in [true, false] {
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down) else {
            throw Failure(description: "キーの出来事を作れない")
        }
        event.flags = flags
        if global { event.post(tap: .cghidEventTap) } else { event.postToPid(pid) }
        usleep(20_000)
    }
}

/// 文字をキー入力として前面のアプリへ（システム全体のイベントとして）送る。
func postText(_ text: String) throws {
    let source = CGEventSource(stateID: .hidSystemState)
    let units = Array(text.utf16)
    for down in [true, false] {
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down) else {
            throw Failure(description: "キーの出来事を作れない")
        }
        event.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
        event.post(tap: .cghidEventTap)
        usleep(20_000)
    }
}

func describeDialog(_ dialog: AXUIElement) -> [String: Any] {
    var texts: [String] = []
    var buttons: [String] = []
    for element in descendants(dialog) {
        switch role(element) {
        case "AXStaticText":
            if let value = string(element, kAXValueAttribute), !value.isEmpty { texts.append(value) }
        case "AXButton":
            if let title = string(element, kAXTitleAttribute), !title.isEmpty { buttons.append(title) }
        default: break
        }
    }
    return ["texts": texts, "buttons": buttons]
}

/// 部品の役割・サブロール・名前・値・識別子・フォーカス（診断と `set-field` の結果に出す）。空のものは出さない。
func describeElement(_ element: AXUIElement) -> [String: Any] {
    var d: [String: Any] = ["role": role(element)]
    for (key, name) in [
        ("subrole", kAXSubroleAttribute), ("title", kAXTitleAttribute),
        ("identifier", kAXIdentifierAttribute),
    ] {
        if let value = string(element, name), !value.isEmpty { d[key] = value }
    }
    if let value = attribute(element, kAXValueAttribute) {
        let text = (value as? String) ?? "\(value)"
        if !text.isEmpty { d["value"] = String(text.prefix(120)) }
    }
    if (attribute(element, kAXFocusedAttribute) as? Bool) == true { d["focused"] = true }
    return d
}

/// 開く画面の「フォルダへ移動」の欄の候補。開く画面には検索の欄（AXSearchField）もあり、木の順では「フォルダへ
/// 移動」の欄より先に来ることがある（macOS 15）。検索の欄は除き、ダイアログの中に重なったシートの欄を先にする。
func pathFields(_ application: AXUIElement) -> [AXUIElement] {
    func isTextField(_ element: AXUIElement) -> Bool {
        ["AXTextField", "AXComboBox"].contains(role(element))
            && string(element, kAXSubroleAttribute) != "AXSearchField"
    }
    var candidates: [AXUIElement] = []
    for scope in dialogs(application) {
        for sheet in descendants(scope).dropFirst() where role(sheet) == "AXSheet" {
            candidates += descendants(sheet).filter(isTextField)
        }
    }
    for scope in dialogs(application) {
        candidates += descendants(scope).filter(isTextField)
    }
    return candidates
}

func run(_ arguments: [String]) throws {
    guard let command = arguments.first else { fail("使い方は with-editor-ax.swift の先頭") }
    let rest = Array(arguments.dropFirst())
    func argument(_ index: Int) -> String {
        guard index < rest.count else { fail("\(command) の引数が足りない") }
        return rest[index]
    }
    switch command {
    case "trusted":
        output(["trusted": AXIsProcessTrusted()])
    case "activate":
        guard let pid = pid_t(argument(0)),
            let running = NSRunningApplication(processIdentifier: pid)
        else { throw Failure(description: "プロセスがない: \(argument(0))") }
        running.activate()
        output(true)
    case "menu":
        let items = try menuItems(app(argument(0)), argument(1)).map { item -> [String: Any] in
            let key = string(item, kAXMenuItemCmdCharAttribute) ?? ""
            let flags = (attribute(item, kAXMenuItemCmdModifiersAttribute) as? Int) ?? 0
            return [
                "title": string(item, kAXTitleAttribute) ?? "",
                "key": key.lowercased(),
                "modifiers": modifierNames(flags, hasKey: !key.isEmpty),
                "enabled": (attribute(item, kAXEnabledAttribute) as? Bool) ?? false,
            ]
        }
        output(items)
    case "press-menu":
        let title = argument(2)
        guard let item = try menuItems(app(argument(0)), argument(1)).first(where: {
            string($0, kAXTitleAttribute) == title
        }) else { throw Failure(description: "項目「\(title)」がない") }
        try press(item)
        output(true)
    case "key", "key-global":
        guard let pid = pid_t(argument(0)) else { fail("pid が数でない") }
        try postKey(pid, argument(1), global: command == "key-global")
        output(true)
    case "type-text":
        try postText(argument(1))
        output(true)
    case "windows":
        let list = windows(app(argument(0))).map { window -> [String: Any] in
            var origin = CGPoint.zero
            var size = CGSize.zero
            if let value = attribute(window, kAXPositionAttribute) {
                AXValueGetValue(value as! AXValue, .cgPoint, &origin)
            }
            if let value = attribute(window, kAXSizeAttribute) {
                AXValueGetValue(value as! AXValue, .cgSize, &size)
            }
            return [
                "title": string(window, kAXTitleAttribute) ?? "",
                "x": origin.x, "y": origin.y, "width": size.width, "height": size.height,
            ]
        }
        output(list)
    case "dialog":
        if let dialog = dialogs(app(argument(0))).first {
            output(describeDialog(dialog))
        } else {
            output(NSNull())
        }
    case "press-button":
        let application = app(argument(0))
        let title = argument(1)
        let scopes = dialogs(application) + [frontWindow(application)].compactMap { $0 }
        for scope in scopes {
            if let button = descendants(scope).first(where: {
                role($0) == "AXButton"
                    && (string($0, kAXTitleAttribute) == title || string($0, kAXIdentifierAttribute) == title)
            }) {
                try press(button)
                output(true)
                return
            }
        }
        throw Failure(description: "ボタン「\(title)」がない")
    case "set-field":
        guard let field = pathFields(app(argument(0))).first else {
            throw Failure(description: "シート・ダイアログに文字の欄がない")
        }
        AXUIElementSetAttributeValue(field, kAXFocusedAttribute as CFString, kCFBooleanTrue)
        let error = AXUIElementSetAttributeValue(
            field, kAXValueAttribute as CFString, argument(1) as CFString)
        if error != .success { throw Failure(description: "欄に入れられない（AXError \(error.rawValue)）") }
        output(describeElement(field))
    case "field":
        if let field = pathFields(app(argument(0))).first {
            output(describeElement(field))
        } else {
            output(NSNull())
        }
    case "confirm-field":
        // 欄を AX の確定（AXConfirm）で確定する。効かなければ、欄のあるシートの確定のボタン（既定のボタン、
        // なければ Cancel 以外のボタン）を押す。キーの送りに頼らない（開く画面は別のプロセスが描くことがある）。
        let application = app(argument(0))
        guard let field = pathFields(application).first else {
            throw Failure(description: "確定する欄がない")
        }
        if AXUIElementPerformAction(field, kAXConfirmAction as CFString) == .success {
            output("AXConfirm")
            return
        }
        var sheet: AXUIElement? = field
        while let current = sheet, role(current) != "AXSheet" {
            sheet = attribute(current, kAXParentAttribute).map { $0 as! AXUIElement }
        }
        guard let sheet else { throw Failure(description: "欄のあるシートがない") }
        let button =
            attribute(sheet, kAXDefaultButtonAttribute).map { $0 as! AXUIElement }
            ?? descendants(sheet).first(where: {
                role($0) == "AXButton" && string($0, kAXIdentifierAttribute) != "CancelButton"
                    && !(string($0, kAXTitleAttribute) ?? "").isEmpty
            })
        guard let button else { throw Failure(description: "シートに確定のボタンがない") }
        try press(button)
        output("button:" + (string(button, kAXTitleAttribute) ?? ""))
    case "tree":
        // 診断: シート・ダイアログ（なければ前面のウィンドウ）の木を、深さと役割・名前・値で出す。
        let application = app(argument(0))
        var scopes = dialogs(application)
        if scopes.isEmpty, let front = frontWindow(application) { scopes = [front] }
        var lines: [String] = []
        func walk(_ element: AXUIElement, _ depth: Int) {
            if depth > 14 { return }
            let d = describeElement(element)
            let text = ["role", "subrole", "title", "value", "identifier", "focused"].compactMap { key in
                d[key].map { "\(key)=\($0)" }
            }.joined(separator: " ")
            lines.append(String(repeating: "  ", count: depth) + text)
            if role(element) == "AXWebArea" { return }
            for child in children(element) { walk(child, depth + 1) }
        }
        for scope in scopes { walk(scope, 0) }
        output(lines)
    case "close-window":
        guard let window = frontWindow(app(argument(0))),
            let button = attribute(window, kAXCloseButtonAttribute)
        else { throw Failure(description: "前面のウィンドウの閉じるボタンがない") }
        try press(button as! AXUIElement)
        output(true)
    default:
        fail("知らないコマンド: \(command)")
    }
}

do {
    try run(Array(CommandLine.arguments.dropFirst()))
} catch {
    fail("\(error)")
}
