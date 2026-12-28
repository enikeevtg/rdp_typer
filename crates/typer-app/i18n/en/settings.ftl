# Settings (owner: U2).

settings-title = Settings

# RDP clients.
settings-clients-title = RDP clients
settings-clients-empty = Add an RDP client to see its sessions.
settings-client-name = Name
settings-client-id = Client ID
settings-client-titles = Service windows, comma separated
settings-client-modes = Has keyboard modes (Unicode/Scancode)
settings-client-remove = Remove client
settings-clients-add = Add from running applications
settings-clients-add-none = No suitable applications
settings-clients-invalid = Every RDP client needs its own non-empty ID.
settings-clients-footer = The RDP session list shows connection windows of these applications. List the titles of service windows to skip.

# New session settings and chat settings fields.
settings-new-session-title = New RDP session settings
settings-new-session-footer = For the first RDP session of a client. New sessions inherit the settings of the last used session of that client.
settings-newline = Line break
settings-newline-enter = Enter
settings-newline-shift-enter = ⇧Enter
settings-strip-indent = No leading indentation
settings-strip-indent-hint = For editors with auto-indent: line indentation is not typed.
settings-pause = Pause between characters
settings-hold = Key hold time
settings-ms = { $value } ms
settings-decrease = Decrease
settings-increase = Increase

# Hotkeys.
settings-hotkeys-title = Hotkeys
settings-hotkey-type-clipboard = Type the clipboard
settings-hotkey-type-clipboard-secret = Same without saving to history
settings-hotkey-collide = The hotkeys are the same
settings-hotkeys-footer = Typing starts once all keys of the hotkey are released.
settings-hotkey-recording = Press a shortcut…
settings-hotkey-cancel-hint = Esc to cancel
settings-hotkey-record-help = Click to record a new shortcut
settings-hotkey-need-mac = Needs ⌃, ⌥ or ⌘
settings-hotkey-need-other = Needs Ctrl, Alt or Win
settings-hotkey-unknown-key = This key cannot be used
settings-hotkey-space = Space
settings-hotkey-error-unsupported = Hotkeys are not supported on this OS.
settings-hotkey-error-occupied = The shortcut is taken by another program or the system.
settings-hotkey-error-unknown-key = Unknown key: { $key }.
settings-hotkey-error-failed = Could not register the shortcut: { $message }

# Typing and history.
settings-typing-title = Typing
settings-keyboard-mode = Switch the Windows App mode
settings-keyboard-mode-hint = Turn on Unicode before typing, restore Scancode afterwards.
settings-confirm-threshold = Confirm text longer than
settings-history-title = History
settings-history-limit = Unpinned messages kept per session
settings-inactive-days = Delete closed RDP sessions after
settings-days-count =
    { $count ->
        [one] { $formatted } day
       *[other] { $formatted } days
    }

# Touch ID or password prompt: the section arrives in stage 5.

# Launch at login.
settings-login = Open at login
settings-login-error-unsupported = Launch at login is not supported on this OS.
settings-login-error-approval = Approval is needed in system settings.
settings-login-error-failed = Launch at login failed: { $message }

# Permissions.
settings-permissions-title = Permissions
settings-permission-accessibility = Accessibility
settings-permission-input-monitoring = Input monitoring
settings-permission-granted = Granted
settings-permission-missing = Not granted
settings-permission-request = Request
settings-permission-open-settings = System settings
settings-permissions-footer = Needed to find session windows, type text and stop typing on a key press.

# Session settings.
settings-chat-window-title = RDP session settings
settings-chat-fallback-title = RDP session
settings-chat-saved = Changes are saved immediately.
settings-connection-title = Connection
settings-connection-method = Launch method
settings-connection-device = Windows App device
settings-connection-file = .rdp file
settings-device-name = Device name
settings-device-hint = Enter the name from the Devices list in Windows App. The client uses the credentials saved there.
settings-device-empty = Enter the device name.
settings-file-label = .rdp file
settings-file-none = Not selected
settings-file-choose = Choose…
settings-file-clear = Remove the file binding
settings-file-hint = Double-clicking a closed session opens the file in the RDP client.
settings-file-not-rdp = Choose a file with the .rdp extension.
settings-done = Done
