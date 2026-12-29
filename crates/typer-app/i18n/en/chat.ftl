# Chat pane (owner: U1b). All keys are prefixed with chat-.

chat-no-selection = Select a session on the left
chat-untitled = Untitled

# Header.
chat-show-window = Show session window
chat-connect = Connect to session
chat-settings = RDP session settings
chat-status-connecting = connecting…
chat-status-closed = window closed
chat-status-needs-visit = window found by title
chat-status-open = window open

# Pinned messages.
chat-pinned-title = Pinned message
chat-pinned-jump = Go to the pinned message
chat-pinned-list = All pinned messages

# Empty history.
chat-empty-title = Nothing sent yet
chat-empty-description = Put the cursor in the session window, type some text and press Enter.

# Message.
chat-secret = ••• { $chars }
chat-expand = Show all
chat-collapse = Collapse
chat-stopped = Stopped: { $typed } of { $total }
chat-stopped-reason = Stopped: { $typed } of { $total }, { $reason }
chat-failed = Error: { $reason }
chat-action-resume = Continue typing…
chat-action-resend = Send again
chat-action-copy = Copy
chat-action-insert = Insert into the input field
chat-action-pin = Pin message
chat-action-unpin = Unpin message
chat-action-delete = Delete from history
chat-menu-resume = Continue typing…
chat-menu-resend = Send again
chat-menu-copy = Copy
chat-menu-insert = Insert into field
chat-menu-pin = Pin message
chat-menu-unpin = Unpin message
chat-menu-delete = Delete

# Date and duration.
chat-date =
    { $month ->
        [1] January
        [2] February
        [3] March
        [4] April
        [5] May
        [6] June
        [7] July
        [8] August
        [9] September
        [10] October
        [11] November
       *[12] December
    } { $day }, { $year }

# Input field.
chat-input-placeholder = Text to type
chat-hint = Enter — type, { $shift } — new line, { $secret } — without saving
chat-send = Type (Enter)
chat-indent-on = Leading indents are on — turn off
chat-indent-off = Leading indents are off — turn on

# Banners above the history.
chat-permissions-title = Permissions required
chat-permission-accessibility = “Accessibility” — typing and windows do not work without it
chat-permission-input-monitoring = “Input Monitoring” — typing cannot be stopped by a keypress without it
chat-permissions-request = Request
chat-permissions-open = Open Settings
chat-dismiss = Dismiss
chat-focusing = Bringing the window forward…
chat-typing-progress = { $typed } of { $total }
chat-stop = Stop
chat-startup-migration-failed = Version 0.1.0 data was not migrated: { $message }. The files were left as they were (copy: { $dir }); changes made in this session are not saved.

# Why sending is blocked.
chat-block-chat-removed = The RDP session entry was deleted
chat-block-typing = Typing in progress
chat-block-showing-session-window = Switching to the session window
chat-block-pending-confirmation = Waiting for confirmation of a long text
chat-block-no-accessibility = No “Accessibility” permission
chat-block-session-closed = The session window is closed

# Errors.
chat-error-session-changed = The session has changed. Open the clear history dialog again.
chat-error-session-or-credentials-changed = The session or its credentials have changed. Open the delete dialog again.
chat-error-not-rdp-file = Choose a connection file with the .rdp extension.
chat-error-not-sent = Not sent: { $reason }
chat-error-client-not-configured = Add this session’s RDP client to the app settings.
chat-error-saved-device-needs-accessibility = Launching a saved device requires “Accessibility”.
chat-error-device-name-missing = Enter the device name in the session settings.
chat-error-connection-file-missing = Choose an .rdp file in the settings of session “{ $title }”.
chat-error-connection-failed = Could not connect to “{ $title }”: { $reason }
chat-error-window-not-appeared = The window “{ $title }” has not appeared yet. Check the connection in the RDP client.
chat-error-window-ambiguous = Several windows are named “{ $title }”. Open the right window manually.
chat-error-window-unavailable = Could not find the window “{ $title }”. Open it manually.
chat-error-window-focus-failed = The window did not come to the front
chat-error-no-front-application = Could not determine the window to type into
chat-error-no-target-window = Typing cancelled: the shortcut was pressed outside a session window and that window cannot be restored
chat-error-typing-failed = Typing failed: { $reason }
chat-error-resume-stale = The session or the message has changed. Check the remaining text again.

# Reasons a connection could not be launched.
chat-launch-unsupported = launching is not supported on this OS
chat-launch-client-not-installed = client is not installed: { $client }
chat-launch-devices-unavailable = the list of saved devices is unavailable
chat-launch-device-not-found = device not found: { $name }
chat-launch-device-ambiguous = device is ambiguous: { $name }
chat-launch-failed = launch failed: { $message }

# Credentials.
credential-error-unavailable = Credentials are not available on this system.
credential-error-locked = Unlock credentials with the key button.
credential-error-editor-in-use = Save or close the open credentials window first.
credential-error-missing-name = Enter a name for the record.
credential-error-duplicate-name = Record names within one session must be different.
credential-error-missing-password = Enter a password for “{ $name }”.
credential-error-missing-login = Enter a login for “{ $name }”.
credential-error-control-character = The login and password of “{ $name }” must be single-line and contain no tabs.
credential-error-storage = The credential store is unavailable. Check the data file and the system keychain.
credential-error-auth = Could not confirm access to credentials{ $detail }
chat-error-history-deleted-credentials-kept = The history was deleted. { $reason }
chat-error-credential-input-stopped = Credential entry stopped: { $reason }. Check the fields in the session window.
