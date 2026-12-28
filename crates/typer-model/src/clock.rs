//! Время приложения. Модель берёт его только отсюда, поэтому тесты детерминированы.

use std::sync::Mutex;

use chrono::{TimeDelta, Utc};
use typer_core::Date;

pub trait Clock: Send + Sync {
    fn now(&self) -> Date;
}

/// Системные часы.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Date {
        Utc::now()
    }
}

/// Часы, которые двигает вызывающий: для тестов.
#[derive(Debug)]
pub struct ManualClock(Mutex<Date>);

impl ManualClock {
    pub fn new(start: Date) -> Self {
        Self(Mutex::new(start))
    }

    pub fn set(&self, date: Date) {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = date;
    }

    pub fn advance(&self, delta: TimeDelta) {
        let mut now = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *now += delta;
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Date {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
