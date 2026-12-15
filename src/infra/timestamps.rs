use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use exif::{In, Reader, Tag, Value};
use rayon::prelude::*;

use crate::domain::timeline::PhotoTime;

pub fn photo_times(paths: &[PathBuf]) -> Vec<Option<PhotoTime>> {
    paths.par_iter().map(|path| read_photo_time(path)).collect()
}

/// Reads the photo's capture time from EXIF, falling back to the file's
/// modification time when EXIF has no usable date.
pub fn read_photo_time(path: &Path) -> Option<PhotoTime> {
    read_exif_time(path).or_else(|| read_modified_time(path))
}

fn read_exif_time(path: &Path) -> Option<PhotoTime> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let exif = Reader::new().read_from_container(&mut reader).ok()?;
    for tag in [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime] {
        if let Some(field) = exif.get_field(tag, In::PRIMARY)
            && let Value::Ascii(values) = &field.value
            && let Some(value) = values.first()
            && let Some(time) = PhotoTime::parse_exif_ascii(value)
        {
            return Some(time);
        }
    }
    None
}

fn read_modified_time(path: &Path) -> Option<PhotoTime> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    local_photo_time(modified)
}

fn local_photo_time(time: SystemTime) -> Option<PhotoTime> {
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(error) => {
            let duration = error.duration();
            -(duration.as_secs() as i64) - i64::from(duration.subsec_nanos() > 0)
        }
    };
    local_photo_time_from_unix(seconds)
}

#[cfg(unix)]
fn local_photo_time_from_unix(seconds: i64) -> Option<PhotoTime> {
    let time = seconds as libc::time_t;
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&time, &mut local) }.is_null() {
        return None;
    }
    PhotoTime::new(
        (local.tm_year + 1900) as u16,
        (local.tm_mon + 1) as u8,
        local.tm_mday as u8,
        local.tm_hour as u8,
        local.tm_min as u8,
        local.tm_sec as u8,
    )
}

#[cfg(windows)]
fn local_photo_time_from_unix(seconds: i64) -> Option<PhotoTime> {
    let time = seconds as libc::time_t;
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_s(&mut local, &time) } != 0 {
        return None;
    }
    PhotoTime::new(
        (local.tm_year + 1900) as u16,
        (local.tm_mon + 1) as u8,
        local.tm_mday as u8,
        local.tm_hour as u8,
        local.tm_min as u8,
        local.tm_sec as u8,
    )
}

#[cfg(not(any(unix, windows)))]
fn local_photo_time_from_unix(seconds: i64) -> Option<PhotoTime> {
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    PhotoTime::new(
        year as u16,
        month as u8,
        day as u8,
        (seconds_of_day / 3600) as u8,
        ((seconds_of_day % 3600) / 60) as u8,
        (seconds_of_day % 60) as u8,
    )
}

#[cfg(not(any(unix, windows)))]
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = month_index + if month_index < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg_with_datetime_original(datetime: &[u8; 20]) -> Vec<u8> {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II*\0");
        tiff.extend_from_slice(&8u32.to_le_bytes());
        // IFD0 at offset 8: a single ExifIFDPointer to offset 26.
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x8769u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&26u32.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        // Exif IFD at offset 26: DateTimeOriginal pointing to offset 44.
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x9003u16.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&20u32.to_le_bytes());
        tiff.extend_from_slice(&44u32.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(tiff.len(), 44);
        tiff.extend_from_slice(datetime);

        let mut payload = b"Exif\0\0".to_vec();
        payload.extend_from_slice(&tiff);
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(&payload);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn reads_datetime_original_from_exif() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        let bytes = jpeg_with_datetime_original(b"2026:11:06 09:20:30\0");
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(
            read_photo_time(&path),
            Some(PhotoTime::new(2026, 11, 6, 9, 20, 30).unwrap())
        );
    }

    #[test]
    fn falls_back_to_file_modified_time_without_exif() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        std::fs::write(&path, b"not a jpeg").unwrap();
        assert!(read_photo_time(&path).is_some());
    }
}
