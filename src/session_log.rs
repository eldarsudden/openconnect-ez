use std::time::{SystemTime, UNIX_EPOCH};

const ROWS: usize = 48;
const COLS: u16 = 120;

/// The terminal remains unmodified for prompt handling. Timestamps decorate its
/// bounded visible rows, so escape sequences and fragmented UTF-8 stay intact.
pub struct SessionLog {
    parser: vt100::Parser,
    rows: Vec<String>,
    timestamps: Vec<Option<String>>,
    text: String,
}

impl SessionLog {
    pub fn new() -> Self {
        Self {
            parser: vt100::Parser::new(ROWS as u16, COLS, 0),
            rows: vec![String::new(); ROWS],
            timestamps: vec![None; ROWS],
            text: String::new(),
        }
    }

    #[cfg(test)]
    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    pub fn contents(&self) -> &str {
        &self.text
    }

    pub fn process(&mut self, bytes: &[u8]) {
        self.process_at(bytes, &local_timestamp());
    }

    fn process_at(&mut self, bytes: &[u8], timestamp: &str) {
        // Handle linefeeds separately to preserve timestamps even when identical
        // lines scroll past the bottom of the terminal.
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            let (body, newline) = if part.last() == Some(&b'\n') {
                (&part[..part.len() - 1], true)
            } else {
                (part, false)
            };
            self.parser.process(body);
            self.sync_rows(timestamp, true);
            if newline {
                let bottom = self.parser.screen().cursor_position().0 as usize == ROWS - 1;
                self.parser.process(b"\n");
                if bottom {
                    self.scroll(1);
                }
                self.sync_rows(timestamp, false);
            }
        }
        self.text.clear();
        if let Some(last) = self.rows.iter().rposition(|row| !row.is_empty()) {
            for i in 0..=last {
                if i > 0 {
                    self.text.push('\n');
                }
                if let Some(timestamp) = &self.timestamps[i] {
                    self.text.push('[');
                    self.text.push_str(timestamp);
                    self.text.push_str("] ");
                }
                self.text.push_str(&self.rows[i]);
            }
        }
    }

    fn scroll(&mut self, count: usize) {
        self.rows.rotate_left(count);
        self.timestamps.rotate_left(count);
        for i in ROWS - count..ROWS {
            self.rows[i].clear();
            self.timestamps[i] = None;
        }
    }

    fn sync_rows(&mut self, timestamp: &str, detect_wrap_scroll: bool) {
        let rows: Vec<_> = self.parser.screen().rows(0, COLS).collect();
        // Long, soft-wrapped output can also scroll without a linefeed. Match
        // the surviving prefix, leaving the final row free for new output.
        if detect_wrap_scroll && rows[..ROWS - 1] != self.rows[..ROWS - 1] {
            for shift in 1..ROWS - 1 {
                let overlap = ROWS - shift - 1;
                let previous = &self.rows[shift..shift + overlap];
                if previous == &rows[..overlap] && previous.iter().any(|r| !r.is_empty()) {
                    self.scroll(shift);
                    break;
                }
            }
        }
        for (i, row) in rows.iter().enumerate() {
            if row.is_empty() {
                self.timestamps[i] = None;
            } else if self.timestamps[i].is_none() || !row.starts_with(&self.rows[i]) {
                self.timestamps[i] = Some(timestamp.into());
            }
        }
        self.rows = rows;
    }
}

fn local_timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let time = seconds as libc::time_t;
    let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
    // localtime_r writes into our own buffer and uses the macOS time zone.
    #[cfg(unix)]
    let result = unsafe { libc::localtime_r(&time, local.as_mut_ptr()) };
    #[cfg(windows)]
    let result = unsafe { libc::localtime_s(local.as_mut_ptr(), &time) == 0 };
    #[cfg(unix)]
    let valid = !result.is_null();
    #[cfg(windows)]
    let valid = result;
    if !valid {
        return format!("Unix {seconds}");
    }
    let local = unsafe { local.assume_init() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        local.tm_year + 1900,
        local.tm_mon + 1,
        local.tm_mday,
        local.tm_hour,
        local.tm_min,
        local.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_cyrillic_and_prompts_get_one_timestamp_per_row() {
        let mut log = SessionLog::new();
        for byte in "\x1b[32mПодключено\x1b[0m\r\nPassword: ".as_bytes() {
            log.process_at(&[*byte], "2026-12-02 12:34:56");
        }
        log.process_at(b"waiting", "2026-12-02 12:34:59");
        assert_eq!(
            log.contents(),
            "[2026-12-02 12:34:56] Подключено\n[2026-12-02 12:34:56] Password: waiting"
        );
        assert!(!log.screen().contents().contains("2026-12-02"));
    }

    #[test]
    fn timestamps_follow_scrolled_rows_and_clear_with_the_screen() {
        let mut log = SessionLog::new();
        for i in 0..60 {
            log.process_at(format!("entry {i}\r\n").as_bytes(), &format!("time-{i}"));
        }
        assert!(!log.contents().contains("entry 0\n"));
        assert!(log.contents().contains("[time-13] entry 13"));
        assert!(log.contents().contains("[time-59] entry 59"));
        assert_eq!(log.contents().lines().count(), ROWS - 1);
        log.process_at(b"\x1b[2J\x1b[Hnew", "later");
        assert_eq!(log.contents(), "[later] new");
    }

    #[test]
    fn repeated_lines_keep_their_own_timestamps_when_scrolling() {
        let mut log = SessionLog::new();
        for i in 0..60 {
            log.process_at(b"same\r\n", &format!("time-{i}"));
        }
        assert!(log.contents().starts_with("[time-13] same\n"));
        assert!(log.contents().ends_with("[time-59] same"));
    }
}
