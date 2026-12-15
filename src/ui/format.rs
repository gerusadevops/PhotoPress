pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if value < MB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{:.2} MB", value / MB)
    }
}

pub fn percent_change(new_bytes: u64, old_bytes: u64) -> String {
    if old_bytes == 0 {
        return String::new();
    }
    let pct = (new_bytes as f64 / old_bytes as f64 - 1.0) * 100.0;
    if pct.abs() < 0.5 {
        " (0%)".to_string()
    } else if pct < 0.0 {
        format!(" (-{:.0}%)", -pct)
    } else {
        format!(" (+{:.0}%)", pct)
    }
}

/// Extrapolates the whole folder's output weight from the compression ratio
/// observed on the reference (previewed) photo.
pub fn estimate_folder_output(
    total_bytes: u64,
    sample_original_bytes: u64,
    sample_estimated_bytes: u64,
) -> u64 {
    if sample_original_bytes == 0 {
        return total_bytes;
    }
    (u128::from(total_bytes) * u128::from(sample_estimated_bytes)
        / u128::from(sample_original_bytes)) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_formatting_is_human_readable() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024 / 2), "2.50 MB");
    }

    #[test]
    fn folder_output_estimate_scales_with_the_reference_ratio() {
        assert_eq!(estimate_folder_output(1000, 100, 25), 250);
        assert_eq!(estimate_folder_output(1000, 0, 25), 1000);
        assert_eq!(
            estimate_folder_output(u64::MAX, 3, 2),
            (u64::MAX as u128 * 2 / 3) as u64
        );
    }

    #[test]
    fn percent_change_formats_savings_and_growth() {
        assert_eq!(percent_change(75, 100), " (-25%)");
        assert_eq!(percent_change(125, 100), " (+25%)");
        assert_eq!(percent_change(100, 100), " (0%)");
        assert_eq!(percent_change(100, 0), "");
    }
}
