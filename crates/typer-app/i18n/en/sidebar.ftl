# Sidebar (owner: U1a).

sidebar-title = RDP sessions
sidebar-collapse = Collapse the RDP sessions list
sidebar-expand = Show the RDP sessions list
sidebar-settings = App settings
sidebar-filter-all = All
sidebar-filter-open = Open
sidebar-filter-closed = Closed

sidebar-row-untitled = Untitled
sidebar-row-connecting = · connecting…
sidebar-row-closed = · window closed
sidebar-row-needs-visit = · double-click to switch
sidebar-row-pin = Pin
sidebar-row-unpin = Unpin
sidebar-row-credentials = Credentials
sidebar-row-credentials-unavailable = Credentials are not available yet

sidebar-empty-closed-title = No closed sessions
sidebar-empty-open-title = No open sessions
sidebar-empty-open-description = Connect to a computer in { $clients } and its session window will appear here.
sidebar-empty-default-client = the RDP client

sidebar-menu-show-window = Show window
sidebar-menu-connect = Connect
sidebar-menu-pin = Pin
sidebar-menu-unpin = Unpin
sidebar-menu-settings = Session settings…
sidebar-menu-clear-history = Clear history…
sidebar-menu-delete-credentials = Delete credentials…
sidebar-menu-delete-chat = Delete RDP session…

sidebar-confirm-cancel = Cancel
sidebar-confirm-clear-history-action = Clear history
sidebar-confirm-clear-history-title = Clear history for “{ $title }”?
sidebar-confirm-clear-history-message = All messages, including pinned ones, will be deleted.
sidebar-confirm-delete-credentials-action = Delete credentials
sidebar-confirm-delete-credentials-title = Delete credentials for “{ $title }”?
sidebar-confirm-delete-credentials-message =
    { $count ->
        [one] The one saved credential of this title will be deleted.
       *[other] All { $count } saved credentials of this title will be deleted.
    } This also affects client windows with the same title.
sidebar-confirm-delete-chat-action = Delete RDP session
sidebar-confirm-delete-chat-title = Delete RDP session “{ $title }”?
sidebar-confirm-delete-chat-message-with-credentials =
    { $count ->
        [one] The message history and the one saved credential of this title will be deleted.
       *[other] The message history and all { $count } saved credentials of this title will be deleted.
    } This also affects client windows with the same title.
sidebar-confirm-delete-chat-message = The message history will be deleted. If the RDP client window is open, the session will reappear in the list with an empty history.
