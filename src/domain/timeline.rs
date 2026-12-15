/// Photos taken within this gap (and on the same day and folder) belong to
/// the same burst.
pub const BURST_GAP_SECONDS: i64 = 10 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PhotoTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl PhotoTime {
    pub fn new(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<Self> {
        let valid = (1970..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=days_in_month(year, month)).contains(&day)
            && hour < 24
            && minute < 60
            && second < 60;
        valid.then_some(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    /// Parses an EXIF `DateTime*` ASCII value (`YYYY:MM:DD HH:MM:SS`).
    pub fn parse_exif_ascii(value: &[u8]) -> Option<Self> {
        let value = value.strip_suffix(b"\0").unwrap_or(value);
        if value.len() < 19
            || value[4] != b':'
            || value[7] != b':'
            || value[10] != b' '
            || value[13] != b':'
            || value[16] != b':'
        {
            return None;
        }
        let year = parse_digits(&value[0..4])? as u16;
        let month = parse_digits(&value[5..7])? as u8;
        let day = parse_digits(&value[8..10])? as u8;
        let hour = parse_digits(&value[11..13])? as u8;
        let minute = parse_digits(&value[14..16])? as u8;
        let second = parse_digits(&value[17..19])? as u8;
        Self::new(year, month, day, hour, minute, second)
    }

    pub fn day_number(self) -> i64 {
        days_from_civil(
            i64::from(self.year),
            i64::from(self.month),
            i64::from(self.day),
        )
    }

    pub fn seconds_of_day(self) -> i64 {
        i64::from(self.hour) * 3600 + i64::from(self.minute) * 60 + i64::from(self.second)
    }

    pub fn abs_seconds(self) -> i64 {
        self.day_number() * 86_400 + self.seconds_of_day()
    }

    pub fn format_day(self) -> String {
        format!("{} {}", MONTHS[usize::from(self.month - 1)], self.day)
    }

    pub fn format_date(self) -> String {
        format!("{}, {}", self.format_day(), self.year)
    }

    pub fn format_time(self) -> String {
        let hour = match self.hour % 12 {
            0 => 12,
            hour => hour,
        };
        let suffix = if self.hour < 12 { "am" } else { "pm" };
        if self.minute == 0 {
            format!("{hour}{suffix}")
        } else {
            format!("{hour}:{:02} {suffix}", self.minute)
        }
    }

    pub fn format_time_range(self, end: Option<PhotoTime>) -> String {
        match end {
            Some(end) if end.format_time() != self.format_time() => {
                format!("{} – {}", self.format_time(), end.format_time())
            }
            _ => self.format_time(),
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn parse_digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0u32, |value, &byte| {
        byte.is_ascii_digit()
            .then(|| value * 10 + u32::from(byte - b'0'))
    })
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 in the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimelineEntry<'a> {
    pub timestamp: Option<PhotoTime>,
    pub folder: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Burst {
    /// Index of the first entry of the burst in the entries slice.
    pub start: usize,
    /// Index past the last entry of the burst.
    pub end: usize,
    pub start_time: Option<PhotoTime>,
    pub end_time: Option<PhotoTime>,
    pub day_start: bool,
    pub folder_start: bool,
}

pub fn detect_bursts(entries: &[TimelineEntry<'_>], gap_seconds: i64) -> Vec<Burst> {
    if entries.is_empty() {
        return Vec::new();
    }
    let gap_seconds = gap_seconds.max(0);
    let mut starts = vec![0usize];
    for (index, pair) in entries.windows(2).enumerate() {
        if starts_new_burst(&pair[0], &pair[1], gap_seconds) {
            starts.push(index + 1);
        }
    }
    let mut bursts = Vec::with_capacity(starts.len());
    for (position, &start) in starts.iter().enumerate() {
        let end = starts.get(position + 1).copied().unwrap_or(entries.len());
        let start_time = entries[start].timestamp;
        let previous = start.checked_sub(1).map(|index| &entries[index]);
        let day_start = match start_time {
            Some(time) => previous
                .and_then(|entry| entry.timestamp)
                .is_none_or(|prev| prev.day_number() != time.day_number()),
            None => false,
        };
        let folder = entries[start].folder;
        let folder_start = folder.is_some() && previous.is_none_or(|entry| entry.folder != folder);
        bursts.push(Burst {
            start,
            end,
            start_time,
            end_time: entries[end - 1].timestamp,
            day_start,
            folder_start,
        });
    }
    bursts
}

fn starts_new_burst(
    previous: &TimelineEntry<'_>,
    current: &TimelineEntry<'_>,
    gap_seconds: i64,
) -> bool {
    if previous.folder != current.folder {
        return true;
    }
    match (previous.timestamp, current.timestamp) {
        (Some(previous_time), Some(current_time)) => {
            current_time.day_number() != previous_time.day_number()
                || current_time.abs_seconds() < previous_time.abs_seconds()
                || current_time.abs_seconds() - previous_time.abs_seconds() > gap_seconds
        }
        (None, None) => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(day: u8, hour: u8, minute: u8) -> PhotoTime {
        PhotoTime::new(2026, 11, day, hour, minute, 0).unwrap()
    }

    #[test]
    fn parses_exif_datetime_ascii() {
        assert_eq!(
            PhotoTime::parse_exif_ascii(b"2026:11:06 09:20:30\0"),
            Some(PhotoTime::new(2026, 11, 6, 9, 20, 30).unwrap())
        );
        assert_eq!(PhotoTime::parse_exif_ascii(b"     :  :     :  :  "), None);
        assert_eq!(PhotoTime::parse_exif_ascii(b"2026:13:06 09:20:30"), None);
    }

    #[test]
    fn formats_dates_and_12_hour_times() {
        assert_eq!(time(6, 9, 20).format_day(), "Nov 6");
        assert_eq!(time(6, 9, 20).format_time(), "9:20 am");
        assert_eq!(time(6, 16, 0).format_time(), "4pm");
        assert_eq!(time(6, 0, 0).format_time(), "12am");
        assert_eq!(time(6, 12, 0).format_time(), "12pm");
        assert_eq!(
            time(6, 9, 20).format_time_range(Some(time(6, 10, 5))),
            "9:20 am – 10:05 am"
        );
        assert_eq!(
            time(6, 9, 20).format_time_range(Some(time(6, 9, 20))),
            "9:20 am"
        );
    }

    #[test]
    fn splits_bursts_on_time_gaps_days_and_folders() {
        let entries = [
            TimelineEntry {
                timestamp: Some(time(6, 9, 0)),
                folder: Some("day1"),
            },
            TimelineEntry {
                timestamp: Some(time(6, 9, 10)),
                folder: Some("day1"),
            },
            TimelineEntry {
                timestamp: Some(time(6, 9, 21)),
                folder: Some("day1"),
            },
            TimelineEntry {
                timestamp: Some(time(7, 9, 0)),
                folder: Some("day1"),
            },
            TimelineEntry {
                timestamp: Some(time(7, 9, 5)),
                folder: Some("day2"),
            },
        ];
        let bursts = detect_bursts(&entries, BURST_GAP_SECONDS);
        assert_eq!(bursts.len(), 4);
        assert_eq!((bursts[0].start, bursts[0].end), (0, 2));
        assert!(bursts[0].day_start);
        assert!(bursts[0].folder_start);
        assert_eq!((bursts[1].start, bursts[1].end), (2, 3));
        assert!(!bursts[1].day_start);
        assert!(!bursts[1].folder_start);
        assert_eq!((bursts[2].start, bursts[2].end), (3, 4));
        assert!(bursts[2].day_start);
        assert!(!bursts[2].folder_start);
        assert_eq!((bursts[3].start, bursts[3].end), (4, 5));
        assert!(!bursts[3].day_start);
        assert!(bursts[3].folder_start);
    }

    #[test]
    fn keeps_photos_at_exactly_ten_minutes_together() {
        let entries = [
            TimelineEntry {
                timestamp: Some(time(6, 9, 0)),
                folder: None,
            },
            TimelineEntry {
                timestamp: Some(time(6, 9, 10)),
                folder: None,
            },
            TimelineEntry {
                timestamp: Some(time(6, 9, 20)),
                folder: None,
            },
        ];
        let bursts = detect_bursts(&entries, BURST_GAP_SECONDS);
        assert_eq!(bursts.len(), 1);
        assert_eq!(bursts[0].end, 3);
        assert_eq!(bursts[0].end_time, Some(time(6, 9, 20)));
    }
}
