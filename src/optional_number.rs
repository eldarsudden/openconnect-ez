//! Decimal input for optional engine settings: empty means engine default.
use eframe::egui::TextBuffer;
use std::ops::Range;

pub struct Number(String);

impl Number {
    pub fn new(value: Option<u32>) -> Self {
        Self(value.map(|value| value.to_string()).unwrap_or_default())
    }

    pub fn value(&self) -> Option<u32> {
        self.0.parse().ok()
    }
}

impl TextBuffer for Number {
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }

    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        &self.0
    }

    fn insert_text(&mut self, text: &str, char_index: usize) -> usize {
        if !text.bytes().all(|byte| byte.is_ascii_digit()) || self.0.len() + text.len() > 10 {
            return 0;
        }
        let mut candidate = self.0.clone();
        let inserted = candidate.insert_text(text, char_index);
        if candidate.is_empty() || candidate.parse::<u32>().is_ok() {
            self.0 = candidate;
            inserted
        } else {
            0
        }
    }

    fn delete_char_range(&mut self, char_range: Range<usize>) {
        self.0.delete_char_range(char_range);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_restores_default_and_zero_stays_an_explicit_value() {
        let mut number = Number::new(None);
        assert_eq!(number.as_str(), "");
        assert_eq!(number.insert_text("0", 0), 1);
        assert_eq!(number.value(), Some(0));
        number.clear();
        assert_eq!(number.value(), None);
        assert_eq!(number.insert_text("4294967295", 0), 10);
        assert_eq!(number.value(), Some(u32::MAX));
        assert_eq!(number.insert_text("6", 10), 0);
        assert_eq!(number.value(), Some(u32::MAX));
        number.clear();
        for invalid in ["-1", "1.5", "NaN", "4294967296", "тест"] {
            assert_eq!(number.insert_text(invalid, 0), 0);
            assert_eq!(number.value(), None);
        }
    }
}
