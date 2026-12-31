//! Single-line receiver name input. Windows IMEs address text in UTF-16 code units.
use crate::{Controls, settings};
use gpui::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window};
use std::ops::Range;

pub struct Editor {
    pub text: String,
    pub selection: Range<usize>,
    pub marked: Option<Range<usize>>,
    too_long: bool,
}

impl Editor {
    pub fn new(text: String) -> Self {
        let end = text.len();
        Self {
            text,
            selection: end..end,
            marked: None,
            too_long: false,
        }
    }

    pub fn exceeds_limit(&self) -> bool {
        self.too_long || !settings::name_fits(self.text.trim())
    }

    pub fn can_save(&self) -> bool {
        !self.too_long && self.marked.is_none() && settings::valid_name(self.text.trim())
    }

    fn to_utf16(&self, range: Range<usize>) -> Range<usize> {
        let offset = |i| self.text[..i].encode_utf16().count();
        offset(range.start)..offset(range.end)
    }

    fn bytes(&self, range: Range<usize>) -> Range<usize> {
        let offset = |i: usize| {
            let mut count = 0;
            for (index, ch) in self.text.char_indices() {
                count += ch.len_utf16();
                if count > i {
                    return index;
                }
            }
            self.text.len()
        };
        offset(range.start)..offset(range.end.max(range.start))
    }

    pub fn replace(&mut self, range: Option<Range<usize>>, value: &str, composing: bool) {
        let range = range
            .map(|r| self.bytes(r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.clone());
        if value.chars().any(char::is_control) {
            return;
        }
        // Keep room for transient IME text. Never truncate a pasted name silently.
        if value.len() > 128 || self.text.len() - range.len() + value.len() > 128 {
            self.too_long = true;
            return;
        }
        self.too_long = false;
        let start = range.start;
        self.text.replace_range(range, value);
        let end = start + value.len();
        self.selection = end..end;
        self.marked = (composing && start != end).then_some(start..end);
    }

    pub fn key(&mut self, key: &str) {
        if self.marked.is_some() {
            return;
        }
        let Range { start, end } = self.selection;
        let previous = self.text[..start]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = end + self.text[end..].chars().next().map_or(0, char::len_utf8);
        let position = match key {
            "left" => {
                if start == end {
                    previous
                } else {
                    start
                }
            }
            "right" => {
                if start == end {
                    next
                } else {
                    end
                }
            }
            "home" => 0,
            "end" => self.text.len(),
            "select-all" => {
                self.selection = 0..self.text.len();
                return;
            }
            "backspace" | "delete" => {
                if start == end {
                    self.selection = if key == "backspace" {
                        previous..end
                    } else {
                        start..next
                    };
                }
                self.replace(None, "", false);
                return;
            }
            _ => return,
        };
        self.selection = position..position;
    }
}

impl EntityInputHandler for Controls {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let e = self.editing.as_ref()?;
        let bytes = e.bytes(range);
        *adjusted = Some(e.to_utf16(bytes.clone()));
        Some(e.text[bytes].to_string())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let e = self.editing.as_ref()?;
        Some(UTF16Selection {
            range: e.to_utf16(e.selection.clone()),
            reversed: false,
        })
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = &mut self.editing {
            e.selection = e.bytes(range);
            cx.notify();
        }
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let e = self.editing.as_ref()?;
        Some(e.to_utf16(e.marked.clone()?))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = &mut self.editing {
            e.marked = None;
            cx.notify();
        }
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = &mut self.editing {
            e.replace(range, value, false);
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = &mut self.editing {
            e.replace(range, value, true);
            if let (Some(marked), Some(selected)) = (&e.marked, selected) {
                let m = e.to_utf16(marked.clone());
                let clamp = |i: usize| m.start + i.min(m.len());
                e.selection = e.bytes(clamp(selected.start)..clamp(selected.end));
            }
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.editing.as_ref().map(|_| bounds)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ime_composition_replaces_only_the_marked_text() {
        let mut e = Editor::new("PC 1".into());
        e.key("home");
        e.replace(None, "か", true);
        e.replace(None, "かいぎ", true);
        assert!(!e.can_save());
        e.replace(None, "会議室", false);
        assert_eq!(e.text, "会議室PC 1");
        assert!(e.can_save());
        e.key("backspace");
        e.key("delete");
        assert_eq!(e.text, "会議C 1");
        e.key("select-all");
        e.replace(None, "新しい名前", false);
        assert_eq!(e.text, "新しい名前");
    }

    #[test]
    fn name_limit_is_applied_after_trimming_for_both_help_and_save() {
        let mut e = Editor::new(format!(" {} ", "室".repeat(16)));
        assert!(!e.exceeds_limit() && e.can_save());
        e.replace(None, "A", false);
        assert!(e.exceeds_limit() && !e.can_save());
    }

    #[test]
    fn partial_surrogates_and_long_pastes_do_not_split_characters() {
        let mut e = Editor::new("A😀室".into());
        assert_eq!(e.bytes(2..3), 1..5);
        assert_eq!(e.to_utf16(1..5), 1..3);
        e.replace(Some(1..3), "B", false);
        assert_eq!(e.text, "AB室");
        e.replace(None, &"Z".repeat(1024), false);
        assert!(!e.can_save());
        assert_eq!(e.text, "AB室");
    }
}
