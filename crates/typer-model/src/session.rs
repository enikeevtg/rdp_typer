//! Переход к окну сессии и запуск закрытой сессии.

use typer_core::{ConnectionMethod, SessionWindow};
use typer_platform::{LaunchError, WindowLookupError};
use uuid::Uuid;

use crate::error::ModelError;
use crate::event::{ModelEvent, OpId, UiRequest};
use crate::model::{AppModel, Connect, Showing};

impl AppModel {
    pub fn is_connecting(&self, chat_id: Uuid) -> bool {
        self.connecting.contains_key(&chat_id)
    }

    /// Поднять окно чата без набора.
    pub fn can_show_session_window(&self, chat_id: Uuid) -> bool {
        !self.is_typing()
            && self.showing.is_none()
            && self.pending.is_none()
            && self.permissions.accessibility
            && self.row(chat_id).is_some_and(typer_core::ChatRow::is_active)
    }

    pub fn show_session_window(&mut self, chat_id: Uuid) {
        if !self.can_show_session_window(chat_id) {
            return;
        }
        let Some(session) = self.row(chat_id).and_then(|r| r.session.clone()) else {
            return;
        };
        self.error = None;
        let op = self.next_op();
        self.showing = Some(Showing::Raise {
            op,
            session: session.clone(),
        });
        let sink = self.sink.clone();
        self.backend.windows.raise_session(
            &session,
            Box::new(move |result| sink(ModelEvent::WindowRaised { op, result })),
        );
    }

    /// Можно ли открыть сессию: показать окно или запустить подключение.
    pub fn can_open_session(&self, chat_id: Uuid) -> bool {
        let Some(row) = self.row(chat_id) else { return false };
        if row.is_active() {
            return self.can_show_session_window(chat_id);
        }
        if self.is_typing()
            || self.showing.is_some()
            || self.pending.is_some()
            || self.is_connecting(chat_id)
            || !self.settings.clients.iter().any(|c| c.client_id == row.chat.client_id)
        {
            return false;
        }
        match row.chat.effective_connection_method() {
            ConnectionMethod::File => row.chat.connection_file_path.is_some(),
            ConnectionMethod::SavedDevice => {
                self.permissions.accessibility && !row.chat.effective_connection_device_name().trim().is_empty()
            }
        }
    }

    /// Двойной клик: открывает активное окно или запускает сохранённое подключение.
    pub fn open_session(&mut self, chat_id: Uuid) {
        let Some(row) = self.row(chat_id) else { return };
        if row.is_active() {
            self.show_session_window(chat_id);
            return;
        }
        if self.is_typing() || self.showing.is_some() || self.pending.is_some() || self.is_connecting(chat_id) {
            return;
        }
        let title = row.chat.title.clone();
        let client_id = row.chat.client_id.clone();
        if !self.settings.clients.iter().any(|c| c.client_id == client_id) {
            self.error = Some(ModelError::ClientNotConfigured);
            return;
        }
        let method = row.chat.effective_connection_method();
        let device_name = row.chat.effective_connection_device_name().to_owned();
        let file = row.chat.connection_file_path.clone();
        if method == ConnectionMethod::SavedDevice {
            if !self.permissions.accessibility {
                self.error = Some(ModelError::SavedDeviceNeedsAccessibility);
                return;
            }
            if device_name.trim().is_empty() {
                self.error = Some(ModelError::DeviceNameMissing);
                return;
            }
        } else if file.is_none() {
            self.error = Some(ModelError::ConnectionFileMissing { title });
            return;
        }
        self.error = None;
        let op = self.next_op();
        self.connecting.insert(
            chat_id,
            Connect {
                attempt: op,
                title: title.clone(),
                deadline: None,
            },
        );
        self.showing = Some(Showing::Launch { op, chat_id, title });
        let sink = self.sink.clone();
        let done = Box::new(move |result| sink(ModelEvent::LaunchFinished { op, result }));
        match (method, file) {
            (ConnectionMethod::SavedDevice, _) => self.backend.launcher.launch_saved_device(&device_name, done),
            (ConnectionMethod::File, Some(path)) => {
                self.backend
                    .launcher
                    .launch_file(std::path::Path::new(&path), &client_id, done);
            }
            (ConnectionMethod::File, None) => {}
        }
    }

    pub(crate) fn launch_finished(&mut self, op: OpId, result: Result<(), LaunchError>) {
        let Some(Showing::Launch {
            op: current,
            chat_id,
            title,
        }) = &self.showing
        else {
            return;
        };
        if *current != op {
            return;
        }
        let (chat_id, title) = (*chat_id, title.clone());
        self.showing = None;
        if self.connecting.get(&chat_id).map(|c| c.attempt) != Some(op) {
            return;
        }
        if let Err(error) = result {
            self.connecting.remove(&chat_id);
            self.error = Some(ModelError::ConnectionFailed { title, error });
        } else {
            self.sync_sessions();
            let deadline = self.clock.now() + crate::model::CONNECT_TIMEOUT;
            if let Some(connect) = self.connecting.get_mut(&chat_id)
                && connect.attempt == op
            {
                connect.deadline = Some(deadline);
            }
        }
    }

    /// Ошибка поиска окна: сообщение и, если впереди окно того же клиента,
    /// просьба показать главное окно.
    pub(crate) fn report(&mut self, error: WindowLookupError, session: &SessionWindow) {
        self.error = Some(ModelError::Window {
            error,
            title: session.title.clone(),
        });
        let client_in_front = self
            .backend
            .windows
            .frontmost_application()
            .is_some_and(|app| app.client_id == session.client_id);
        if client_in_front {
            self.ui_requests.push(UiRequest::OpenMainWindow);
        }
    }
}
