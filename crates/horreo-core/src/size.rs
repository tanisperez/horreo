//! Sizes as people read them, in powers of 1000 as the systems' own file managers on Linux.

/// A number and its unit. The app writes the number with the separators of its language.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub value: f64,
    /// Decimals to show: one under 10 of a unit above KB, none otherwise.
    pub decimals: usize,
    pub unit: &'static str,
}

/// `bytes` in the largest unit that leaves at least 1.
pub fn readable(bytes: u64) -> Size {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    // 999.5 would round to 1000 of this unit: it is 1 of the next one.
    while value >= 999.5 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    let decimals = usize::from(unit > 1 && value < 9.95);
    Size {
        value,
        decimals,
        unit: UNITS[unit],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: u64) -> String {
        let size = readable(bytes);
        format!("{:.*} {}", size.decimals, size.value, size.unit)
    }

    #[test]
    fn each_size_uses_its_unit() {
        assert_eq!(text(0), "0 B");
        assert_eq!(text(999), "999 B");
        assert_eq!(text(248_000), "248 KB");
        assert_eq!(text(4_200_000), "4.2 MB");
        assert_eq!(text(84_300_000), "84 MB");
        assert_eq!(text(999_999), "1.0 MB");
        assert_eq!(text(1_800_000_000), "1.8 GB");
        assert_eq!(text(u64::MAX), "18447 PB");
    }
}
