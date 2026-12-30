//! Lightweight in-memory clipboard history (zero disk persistence for privacy).
//!
//! Stores up to 25 deduplicated UTF-8 text snippets (most-recent-first) and
//! integrates directly with the Win32 `CF_UNICODETEXT` clipboard APIs.

use std::ptr;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT: u32 = 13;
const MAX_HISTORY_ITEMS: usize = 25;
const MAX_TEXT_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct ClipboardHistory {
    items: Vec<String>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardHistory {
    pub fn new() -> Self {
        Self {
            items: Vec::with_capacity(MAX_HISTORY_ITEMS),
        }
    }

    /// Captures the current Windows clipboard text (`CF_UNICODETEXT`) if valid,
    /// non-empty, and <= 64 KB.
    pub fn capture_current(&mut self) {
        if let Some(text) = read_clipboard_text() {
            self.push_text(text);
        }
    }

    /// Inserts a text entry at the front (most-recent-first), deduplicating
    /// existing entries and enforcing the 25-item and 64 KB bounds.
    pub fn push_text(&mut self, text: String) {
        if text.trim().is_empty() || text.len() > MAX_TEXT_BYTES {
            return;
        }
        if let Some(pos) = self.items.iter().position(|existing| existing == &text) {
            if pos == 0 {
                return;
            }
            self.items.remove(pos);
        }
        self.items.insert(0, text);
        if self.items.len() > MAX_HISTORY_ITEMS {
            self.items.truncate(MAX_HISTORY_ITEMS);
        }
    }

    /// Searches stored clipboard items case-insensitively, returning
    /// `(index, &str)` pairs in most-recent-first order.
    #[allow(dead_code)]
    pub fn search(&self, query: &str) -> Vec<(usize, &str)> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self
                .items
                .iter()
                .enumerate()
                .map(|(i, s)| (i, s.as_str()))
                .collect();
        }
        self.items
            .iter()
            .enumerate()
            .filter(|(_, s)| s.to_ascii_lowercase().contains(&q))
            .map(|(i, s)| (i, s.as_str()))
            .collect()
    }

    /// Returns all stored items in most-recent-first order.
    pub fn items(&self) -> &[String] {
        &self.items
    }

    /// Copies the given UTF-8 string to the Win32 clipboard as `CF_UNICODETEXT`.
    pub fn copy_text(text: &str) -> bool {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let byte_len = wide.len() * std::mem::size_of::<u16>();

        unsafe {
            let hmem = match GlobalAlloc(GMEM_MOVEABLE, byte_len) {
                Ok(h) => h,
                Err(_) => return false,
            };

            let dst = GlobalLock(hmem) as *mut u16;
            if dst.is_null() {
                let _ = GlobalFree(hmem);
                return false;
            }
            ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(hmem);

            if OpenClipboard(HWND::default()).is_err() {
                let _ = GlobalFree(hmem);
                return false;
            }

            let ok = if EmptyClipboard().is_ok() {
                SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_ok()
            } else {
                false
            };

            let _ = CloseClipboard();

            if !ok {
                // Only free if Windows did not take ownership via SetClipboardData.
                let _ = GlobalFree(hmem);
            }
            ok
        }
    }
}

fn read_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }

        let result = (|| -> Option<String> {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            if handle.0.is_null() {
                return None;
            }
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }

            // Bounded scan up to MAX_TEXT_BYTES UTF-16 code units + 1 so huge
            // clipboard blobs never stall or over-allocate.
            let max_units = MAX_TEXT_BYTES;
            let mut len = 0usize;
            while len <= max_units && *ptr.add(len) != 0 {
                len += 1;
            }

            let text = if len <= max_units {
                let slice = std::slice::from_raw_parts(ptr, len);
                String::from_utf16(slice).ok()
            } else {
                None
            };

            let _ = GlobalUnlock(hglobal);
            text
        })();

        let _ = CloseClipboard();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedupes_and_moves_to_front() {
        let mut h = ClipboardHistory::new();
        h.push_text("alpha".to_string());
        h.push_text("beta".to_string());
        h.push_text("gamma".to_string());
        h.push_text("alpha".to_string());

        assert_eq!(h.items(), &["alpha", "gamma", "beta"]);
    }

    #[test]
    fn enforces_capacity_and_filters_empty_or_huge() {
        let mut h = ClipboardHistory::new();
        h.push_text("   \n\t ".to_string());
        h.push_text("x".repeat(MAX_TEXT_BYTES + 1));
        assert!(h.items().is_empty());

        for i in 0..30 {
            h.push_text(format!("item-{i}"));
        }
        assert_eq!(h.items().len(), MAX_HISTORY_ITEMS);
        assert_eq!(h.items()[0], "item-29");
        assert_eq!(h.items()[24], "item-5");
    }

    #[test]
    fn searches_case_insensitively() {
        let mut h = ClipboardHistory::new();
        h.push_text("Hello World".to_string());
        h.push_text("#cba6f7".to_string());
        h.push_text("RustBar v3".to_string());

        let all = h.search("");
        assert_eq!(all.len(), 3);

        let matches = h.search("rust");
        assert_eq!(matches, vec![(0, "RustBar v3")]);

        let hex = h.search("CBA6");
        assert_eq!(hex, vec![(1, "#cba6f7")]);
    }
}
