# App shell (owner: shell). Screens have their own files.

app-title = RDP Typer
placeholder = …

window-main-title = RDP Typer
window-settings-title = RDP Typer Settings

menu-settings = Settings…
menu-quit = Quit RDP Typer

# Status item (menu bar or tray) menu.
status-open-window = Open RDP Typer
status-open-settings = Settings…
status-stop = Stop
status-quit = Quit

# Typing stop reasons (stored in history as is).
stop-reason-user-key = key pressed
stop-reason-user-modifier = modifier pressed
stop-reason-mouse-click = mouse click
stop-reason-focus-lost = the RDP window lost focus
stop-reason-stop-requested = stopped by the user

# Typing errors.
typing-error-already-typing = Typing is already in progress
typing-error-permission-denied = No permission to send keystrokes (Accessibility)
typing-error-client-not-frontmost = The client window is not in front
typing-error-keyboard-mode-failed = Could not switch the keyboard mode
typing-error-event-creation-failed = Could not create a keyboard event source
typing-error-target-elevated = The client window runs as administrator: start RDP Typer with the same rights
typing-error-unsupported = Typing is not supported on this OS
typing-error-other = { $message }

chars-count =
    { $count ->
        [one] { $formatted } character
       *[other] { $formatted } characters
    }

# Data file problems.
storage-issue-recovered = A damaged file was kept as “{ $file }”.
storage-issue-read = Could not read “{ $file }”. Fix the problem and restart the app. { $message }
storage-issue-write = Could not save “{ $file }”. { $message }

# History mark and the access confirmation prompt for credentials.
credential-entered = Entered credentials “{ $name }”
credential-auth-reason = Open RDP Typer credentials
window-credentials-title = Credentials — { $title }
