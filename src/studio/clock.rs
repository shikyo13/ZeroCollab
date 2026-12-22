//! Times of day on this computer's clock.

/// Seconds in a day.
const DAY: f64 = 86_400.;

/// A moment in local time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Moment {
    month: u16,
    day: u16,
    hour: u16,
    minute: u16,
}
impl Moment {
    /// The moment `seconds` after 1970.
    pub fn at(seconds: f64) -> Self {
        let mut t = windows_time(seconds);
        t.month = t.month.clamp(1, 12);
        t
    }
    /// "13:45"
    pub fn time(self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
    /// "21 Dec"
    pub fn date(self) -> String {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        format!("{} {}", self.day, MONTHS[usize::from(self.month) - 1])
    }
    /// The time, with the date when that is not the day of `now`.
    pub fn beside(self, now: Self) -> String {
        if (self.month, self.day) == (now.month, now.day) {
            self.time()
        } else {
            format!("{}, {}", self.date(), self.time())
        }
    }
}
pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |t| t.as_secs_f64())
}
#[cfg(windows)]
fn windows_time(seconds: f64) -> Moment {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    /// Windows counts tenths of a microsecond from 1601.
    const TICKS: f64 = 1e7;
    const FROM_1601: u64 = 11_644_473_600 * 10_000_000;
    let ticks = (seconds.clamp(0., DAY * 365. * 1000.) * TICKS) as u64 + FROM_1601;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: SYSTEMTIME is plain numbers, for which zero is a value.
    let (mut utc, mut local) = unsafe { std::mem::zeroed::<(SYSTEMTIME, SYSTEMTIME)>() };
    // SAFETY: every pointer is to a live local. No time zone means this
    // computer's own.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc);
        if SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0 {
            local = utc;
        }
    }
    Moment {
        month: local.wMonth,
        day: local.wDay,
        hour: local.wHour,
        minute: local.wMinute,
    }
}
#[cfg(not(windows))]
fn windows_time(seconds: f64) -> Moment {
    let minutes = (seconds.rem_euclid(DAY) / 60.) as u16;
    Moment {
        month: 1,
        day: 1,
        hour: minutes / 60,
        minute: minutes % 60,
    }
}

#[cfg(test)]
#[test]
fn moments_read_as_times_and_dates() {
    let a = Moment {
        month: 12,
        day: 21,
        hour: 9,
        minute: 5,
    };
    assert_eq!(a.beside(Moment { hour: 13, ..a }), "09:05");
    assert_eq!(a.beside(Moment { day: 22, ..a }), "21 Dec, 09:05");
    // An hour later is an hour later in every time zone.
    let (x, y) = (Moment::at(1.7e9), Moment::at(1.7e9 + 3600.));
    assert_eq!((x.hour + 1) % 24, y.hour);
    assert_eq!(x.minute, y.minute);
}
