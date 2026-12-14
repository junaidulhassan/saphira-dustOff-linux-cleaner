pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["kB", "MB", "GB", "TB", "PB"];
    if bytes < 1000 {
        return if bytes == 1 {
            "1 byte".to_string()
        } else {
            format!("{bytes} bytes")
        };
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 999.95 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", count(n), if n == 1 { one } else { many })
}

pub fn days(d: u64) -> String {
    match d {
        0 => "less than a day".to_string(),
        1..=59 => plural(d, "day", "days"),
        60..=729 => plural(d / 30, "month", "months"),
        _ => plural(d / 365, "year", "years"),
    }
}

pub fn relative(timestamp: i64, now: i64) -> String {
    let delta = (now - timestamp).max(0);
    match delta {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{} ago", plural((delta / 60) as u64, "minute", "minutes")),
        3600..=86_399 => format!("{} ago", plural((delta / 3600) as u64, "hour", "hours")),
        86_400..=172_799 => "yesterday".to_string(),
        _ => format!("{} ago", days((delta / 86_400) as u64)),
    }
}

pub fn percent(fraction: f64) -> String {
    let p = (fraction * 100.0).clamp(0.0, 100.0);
    if p > 0.0 && p < 1.0 {
        "<1%".to_string()
    } else {
        format!("{p:.0}%")
    }
}

pub fn duration_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.1} s", ms as f64 / 1000.0)
    } else {
        format!("{} min {} s", ms / 60_000, (ms % 60_000) / 1000)
    }
}

pub fn rate(bytes: u64, ms: u64) -> String {
    if ms == 0 {
        return String::new();
    }
    format!("{}/s", size((bytes as f64 * 1000.0 / ms as f64) as u64))
}
