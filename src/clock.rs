//! Системный триггер времени на базе Linux `timerfd` (`CLOCK_REALTIME` + `TFD_TIMER_CANCEL_ON_SET`).
//!
//! Не использует фоновые потоки и периодический поллинг: ядро само будит дескриптор
//! ровно в `00` секунд каждой минуты, а также мгновенно при ручном или NTP-переводе
//! системного времени / часового пояса.

use std::os::fd::{AsFd, BorrowedFd};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Local;
use nix::sys::time::TimeSpec;
use nix::sys::timerfd::{
    ClockId, Expiration, TimerFd, TimerFlags, TimerSetTimeFlags,
};

pub struct MinuteClock {
    tfd: TimerFd,
    last_sent: String,
}

impl MinuteClock {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let tfd = TimerFd::new(
            ClockId::CLOCK_REALTIME,
            TimerFlags::TFD_NONBLOCK | TimerFlags::TFD_CLOEXEC,
        )?;
        let mut clock = Self {
            tfd,
            last_sent: String::new(),
        };
        clock.arm_next_minute()?;
        clock.last_sent = Self::format_now();
        Ok(clock)
    }

    pub fn as_fd(&self) -> BorrowedFd<'_> {
        self.tfd.as_fd()
    }

    pub fn format_now() -> String {
        Local::now().format("%H:%M").to_string()
    }

    /// Вычислить абсолютный timestamp следующей границы минуты (`XX:XX:00`)
    /// и взвести `timerfd` с флагом `TFD_TIMER_CANCEL_ON_SET`.
    pub fn arm_next_minute(&self) -> Result<(), Box<dyn std::error::Error>> {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let next_minute_secs = (now_secs - (now_secs % 60) + 60) as i64;

        let flags =
            TimerSetTimeFlags::TFD_TIMER_ABSTIME | TimerSetTimeFlags::TFD_TIMER_CANCEL_ON_SET;
        self.tfd.set(
            Expiration::OneShot(TimeSpec::new(next_minute_secs, 0)),
            flags,
        )?;
        Ok(())
    }

    /// Вызывается при срабатывании `POLLIN` на `timerfd`.
    /// Перевзводит на следующую границу минуты и возвращает `Some("HH:MM")`, если время изменилось.
    pub fn on_triggered(&mut self) -> Option<String> {
        let _ = self.tfd.wait();
        let _ = self.arm_next_minute();

        let current = Self::format_now();
        if current != self.last_sent {
            self.last_sent = current.clone();
            Some(current)
        } else {
            None
        }
    }
}
