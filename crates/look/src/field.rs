//! One line of text to type into. Works with Japanese input methods.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, Div, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, InspectorElementId, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Render, Role, ShapedLine, SharedString,
    Style, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px,
    relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::parts::{pt, row};
use crate::{Icon, Painted};

actions!(
    field,
    [
        Backspace,
        Delete,
        BackspaceWord,
        DeleteWord,
        Left,
        Right,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Paste,
        Cut,
        Copy,
        Undo,
        Redo,
        Submit,
        Cancel
    ]
);

pub(crate) fn keys(cx: &mut App) {
    let on = Some("Field");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, on),
        KeyBinding::new("shift-backspace", Backspace, on),
        KeyBinding::new("delete", Delete, on),
        KeyBinding::new("ctrl-backspace", BackspaceWord, on),
        KeyBinding::new("ctrl-delete", DeleteWord, on),
        KeyBinding::new("left", Left, on),
        KeyBinding::new("right", Right, on),
        KeyBinding::new("ctrl-left", WordLeft, on),
        KeyBinding::new("ctrl-right", WordRight, on),
        KeyBinding::new("shift-left", SelectLeft, on),
        KeyBinding::new("shift-right", SelectRight, on),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, on),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, on),
        KeyBinding::new("ctrl-a", SelectAll, on),
        KeyBinding::new("home", Home, on),
        KeyBinding::new("end", End, on),
        KeyBinding::new("shift-home", SelectHome, on),
        KeyBinding::new("shift-end", SelectEnd, on),
        KeyBinding::new("ctrl-v", Paste, on),
        KeyBinding::new("shift-insert", Paste, on),
        KeyBinding::new("ctrl-x", Cut, on),
        KeyBinding::new("ctrl-c", Copy, on),
        KeyBinding::new("ctrl-z", Undo, on),
        KeyBinding::new("ctrl-shift-z", Redo, on),
        KeyBinding::new("ctrl-y", Redo, on),
        KeyBinding::new("enter", Submit, on),
        KeyBinding::new("escape", Cancel, on),
    ]);
}

pub enum FieldEvent {
    Changed,
    /// Enter was pressed.
    Submitted,
    /// Escape was pressed.
    Cancelled,
}

pub struct Field {
    focus: FocusHandle,
    text: SharedString,
    placeholder: SharedString,
    selected: Range<usize>,
    /// The cursor stands at the start of the selection.
    backwards: bool,
    /// Text the input method is still working on.
    marked: Option<Range<usize>>,
    before: Vec<(SharedString, usize)>,
    after: Vec<(SharedString, usize)>,
    line: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
    scrolled: Pixels,
    dragging: bool,
    /// Shows dots, for keys and passwords.
    secret: bool,
}

/// Stands for one letter of a secret.
const DOT: &str = "•";

impl EventEmitter<FieldEvent> for Field {}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Field {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            text: SharedString::default(),
            placeholder: placeholder.into(),
            selected: 0..0,
            backwards: false,
            marked: None,
            before: Vec::new(),
            after: Vec::new(),
            line: None,
            bounds: None,
            scrolled: px(0.),
            dragging: false,
            secret: false,
        }
    }

    /// For keys and passwords: shows dots and gives nothing to the clipboard.
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// Changes the text from the program's side. Nobody is told about it.
    pub fn set(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        if text != self.text {
            self.text = text;
            self.selected = self.text.len()..self.text.len();
            self.backwards = false;
            self.marked = None;
            self.scrolled = px(0.);
            cx.notify();
        }
    }

    pub fn placeholder(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        if text != self.placeholder {
            self.placeholder = text;
            cx.notify();
        }
    }

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.selected = 0..self.text.len();
        self.backwards = false;
        cx.notify();
    }

    /// What stands on the screen.
    fn shown(&self) -> SharedString {
        if self.secret { DOT.repeat(self.text.chars().count()).into() } else { self.text.clone() }
    }

    /// The place in `shown` for a place in the text.
    fn shown_at(&self, at: usize) -> usize {
        if self.secret { self.text[..at].chars().count() * DOT.len() } else { at }
    }

    /// The place in the text for a place in `shown`.
    fn text_at(&self, at: usize) -> usize {
        if !self.secret {
            return at.min(self.text.len());
        }
        self.text.char_indices().nth(at / DOT.len()).map_or(self.text.len(), |(at, _)| at)
    }

    fn cursor(&self) -> usize {
        if self.backwards { self.selected.start } else { self.selected.end }
    }

    fn go(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = to..to;
        self.backwards = false;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn stretch(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.backwards {
            self.selected.start = to;
        } else {
            self.selected.end = to;
        }
        if self.selected.end < self.selected.start {
            self.backwards = !self.backwards;
            self.selected = self.selected.end..self.selected.start;
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn step_back(&self, from: usize) -> usize {
        self.text.grapheme_indices(true).rev().find(|(at, _)| *at < from).map_or(0, |(at, _)| at)
    }
    fn step_on(&self, from: usize) -> usize {
        self.text.grapheme_indices(true).find(|(at, _)| *at > from).map_or(self.text.len(), |(at, _)| at)
    }
    fn word_back(&self, from: usize) -> usize {
        self.text.unicode_word_indices().rfind(|(at, _)| *at < from).map_or(0, |(at, _)| at)
    }
    fn word_on(&self, from: usize) -> usize {
        let mut ends = self.text.unicode_word_indices().map(|(at, word)| at + word.len());
        ends.find(|end| *end > from).unwrap_or(self.text.len())
    }

    /// Puts new text in place of a part, and tells everyone.
    fn put(&mut self, range: Range<usize>, new: &str, window: &mut Window, cx: &mut Context<Self>) {
        let new: String = new.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        if self.marked.is_none() {
            self.before.push((self.text.clone(), self.cursor()));
            if self.before.len() > 100 {
                self.before.remove(0);
            }
            self.after.clear();
        }
        self.text = [&self.text[..range.start], &new, &self.text[range.end..]].concat().into();
        let end = range.start + new.len();
        self.selected = end..end;
        self.backwards = false;
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    fn back_in_time(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let now = (self.text.clone(), self.cursor());
        let found = if on { self.after.pop() } else { self.before.pop() };
        let Some((text, cursor)) = found else { return };
        if on {
            self.before.push(now)
        } else {
            self.after.push(now)
        }
        self.text = text;
        self.selected = cursor.min(self.text.len())..cursor.min(self.text.len());
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    fn erase(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.stretch(to, window, cx);
        }
        if !self.selected.is_empty() {
            self.put(self.selected.clone(), "", window, cx);
        }
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        match (&self.bounds, &self.line) {
            (Some(bounds), Some(line)) if !self.text.is_empty() => {
                self.text_at(line.closest_index_for_x(position.x - bounds.left() + self.scrolled))
            }
            _ => 0,
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.index_at(event.position);
        self.dragging = event.click_count == 1;
        match event.click_count {
            1 if event.modifiers.shift => self.stretch(at, window, cx),
            1 => self.go(at, window, cx),
            2 => {
                let words = self.text.split_word_bound_indices().map(|(from, word)| from..from + word.len());
                let word = words.into_iter().find(|w| w.contains(&at)).unwrap_or(at..at);
                self.go(word.start, window, cx);
                self.stretch(word.end, window, cx);
            }
            _ => {
                self.go(0, window, cx);
                self.stretch(self.text.len(), window, cx);
            }
        }
    }

    fn narrow(&self, at: usize) -> usize {
        let mut wide = 0;
        for (narrow, c) in self.text.char_indices() {
            if wide >= at {
                return narrow;
            }
            wide += c.len_utf16();
        }
        self.text.len()
    }
    fn wide(&self, at: usize) -> usize {
        self.text.char_indices().take_while(|(narrow, _)| *narrow < at).map(|(_, c)| c.len_utf16()).sum()
    }
    fn range_from(&self, wide: &Range<usize>) -> Range<usize> {
        let start = self.narrow(wide.start);
        start..self.narrow(wide.end).max(start)
    }
    fn range_to(&self, narrow: &Range<usize>) -> Range<usize> {
        self.wide(narrow.start)..self.wide(narrow.end)
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        wide: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from(&wide);
        actual.replace(self.range_to(&range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to(&self.selected), reversed: self.backwards })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        wide: Option<Range<usize>>,
        new: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = wide.map(|w| self.range_from(&w)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        self.put(range, new, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        wide: Option<Range<usize>>,
        new: &str,
        chosen: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = wide.map(|w| self.range_from(&w)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        let start = range.start;
        self.put(range, new, window, cx);
        self.marked = (!new.is_empty()).then(|| start..start + new.len());
        if let Some(chosen) = chosen {
            let offset = self.wide(start);
            let range = self.range_from(&(offset + chosen.start..offset + chosen.end));
            self.selected = range.start.min(start + new.len())..range.end.min(start + new.len());
        }
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        wide: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.line.as_ref()?;
        let range = self.range_from(&wide);
        let x = |at| bounds.left() + line.x_for_index(self.shown_at(at)) - self.scrolled;
        Some(Bounds::from_corners(point(x(range.start), bounds.top()), point(x(range.end), bounds.bottom())))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.wide(self.index_at(point)))
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("field")
            .w_full()
            .key_context("Field")
            .track_focus(&self.focus)
            .role(Role::TextInput)
            .aria_label(self.placeholder.clone())
            .aria_value(self.shown())
            .cursor_text()
            .on_action(cx.listener(|me, _: &Backspace, window, cx| me.erase(me.step_back(me.cursor()), window, cx)))
            .on_action(cx.listener(|me, _: &Delete, window, cx| me.erase(me.step_on(me.cursor()), window, cx)))
            .on_action(cx.listener(|me, _: &BackspaceWord, window, cx| me.erase(me.word_back(me.cursor()), window, cx)))
            .on_action(cx.listener(|me, _: &DeleteWord, window, cx| me.erase(me.word_on(me.cursor()), window, cx)))
            .on_action(cx.listener(|me, _: &Left, window, cx| {
                let to = if me.selected.is_empty() { me.step_back(me.cursor()) } else { me.selected.start };
                me.go(to, window, cx)
            }))
            .on_action(cx.listener(|me, _: &Right, window, cx| {
                let to = if me.selected.is_empty() { me.step_on(me.cursor()) } else { me.selected.end };
                me.go(to, window, cx)
            }))
            .on_action(cx.listener(|me, _: &WordLeft, window, cx| me.go(me.word_back(me.cursor()), window, cx)))
            .on_action(cx.listener(|me, _: &WordRight, window, cx| me.go(me.word_on(me.cursor()), window, cx)))
            .on_action(cx.listener(|me, _: &SelectLeft, window, cx| me.stretch(me.step_back(me.cursor()), window, cx)))
            .on_action(cx.listener(|me, _: &SelectRight, window, cx| me.stretch(me.step_on(me.cursor()), window, cx)))
            .on_action(
                cx.listener(|me, _: &SelectWordLeft, window, cx| me.stretch(me.word_back(me.cursor()), window, cx)),
            )
            .on_action(
                cx.listener(|me, _: &SelectWordRight, window, cx| me.stretch(me.word_on(me.cursor()), window, cx)),
            )
            .on_action(cx.listener(|me, _: &SelectAll, window, cx| {
                me.go(0, window, cx);
                me.stretch(me.text.len(), window, cx)
            }))
            .on_action(cx.listener(|me, _: &Home, window, cx| me.go(0, window, cx)))
            .on_action(cx.listener(|me, _: &End, window, cx| me.go(me.text.len(), window, cx)))
            .on_action(cx.listener(|me, _: &SelectHome, window, cx| me.stretch(0, window, cx)))
            .on_action(cx.listener(|me, _: &SelectEnd, window, cx| me.stretch(me.text.len(), window, cx)))
            .on_action(cx.listener(|me, _: &Copy, _, cx| {
                if !me.selected.is_empty() && !me.secret {
                    cx.write_to_clipboard(ClipboardItem::new_string(me.text[me.selected.clone()].to_string()))
                }
            }))
            .on_action(cx.listener(|me, _: &Cut, window, cx| {
                if !me.selected.is_empty() && !me.secret {
                    cx.write_to_clipboard(ClipboardItem::new_string(me.text[me.selected.clone()].to_string()));
                    me.put(me.selected.clone(), "", window, cx)
                }
            }))
            .on_action(cx.listener(|me, _: &Paste, window, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    me.put(me.selected.clone(), text.trim_end_matches('\n'), window, cx)
                }
            }))
            .on_action(cx.listener(|me, _: &Undo, window, cx| me.back_in_time(false, window, cx)))
            .on_action(cx.listener(|me, _: &Redo, window, cx| me.back_in_time(true, window, cx)))
            .on_action(cx.listener(|_, _: &Submit, _, cx| cx.emit(FieldEvent::Submitted)))
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(FieldEvent::Cancelled)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(|me, _: &MouseUpEvent, _, _| me.dragging = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|me, _: &MouseUpEvent, _, _| me.dragging = false))
            .on_mouse_move(cx.listener(|me, event: &MouseMoveEvent, window, cx| {
                if me.dragging {
                    me.stretch(me.index_at(event.position), window, cx)
                }
            }))
            .child(Line { field: cx.entity() })
    }
}

/// Draws the text, the cursor and the selection.
struct Line {
    field: Entity<Field>,
}

struct Drawn {
    line: ShapedLine,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    scrolled: Pixels,
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Drawn;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Drawn {
        let (field, paint, style) = (self.field.read(cx), cx.paint(), window.text_style());
        let empty = field.text.is_empty();
        let shown = if empty { field.placeholder.clone() } else { field.shown() };
        let run = |len: usize, marked: bool| TextRun {
            len,
            font: style.font(),
            color: if empty { paint.dim } else { style.color },
            background_color: None,
            underline: marked.then(|| UnderlineStyle { color: Some(paint.accent), thickness: px(2.), wavy: false }),
            strikethrough: None,
        };
        let runs: Vec<TextRun> = match &field.marked {
            Some(marked) if !empty => {
                let (from, to) = (field.shown_at(marked.start), field.shown_at(marked.end));
                [(from, false), (to - from, true), (shown.len() - to, false)]
                    .into_iter()
                    .filter(|(len, _)| *len > 0)
                    .map(|(len, marked)| run(len, marked))
                    .collect()
            }
            _ => vec![run(shown.len(), false)],
        };
        let letters = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(shown, letters, &runs, None);
        // Long text slides, so the cursor is always in sight.
        let cursor = if empty { px(0.) } else { line.x_for_index(field.shown_at(field.cursor())) };
        let width = bounds.size.width;
        let last = (line.width() + px(3.) - width).max(px(0.));
        let scrolled =
            if empty { px(0.) } else { field.scrolled.min(cursor).max(cursor + px(3.) - width).clamp(px(0.), last) };
        let x = |at: Pixels| bounds.left() + at - scrolled;
        let (selection, cursor) = if field.selected.is_empty() || empty {
            let place = Bounds::new(point(x(cursor), bounds.top() + px(1.)), size(px(2.), bounds.size.height - px(2.)));
            (None, Some(fill(place, paint.accent)))
        } else {
            let end = |at| line.x_for_index(field.shown_at(at));
            let (from, to) = (end(field.selected.start), end(field.selected.end));
            let place = Bounds::from_corners(point(x(from), bounds.top()), point(x(to), bounds.bottom()));
            (Some(fill(place, paint.accent.opacity(0.3))), None)
        };
        Drawn { line, cursor, selection, scrolled }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        drawn: &mut Drawn,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.field.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.field.clone()), cx);
        let (line, scrolled) = (drawn.line.clone(), drawn.scrolled);
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            if let Some(selection) = drawn.selection.take() {
                window.paint_quad(selection);
            }
            let origin = point(bounds.left() - scrolled, bounds.top());
            if let Err(e) = line.paint(origin, window.line_height(), TextAlign::Left, None, window, cx) {
                log::debug!("text field: {e}");
            }
            if focus.is_focused(window)
                && let Some(cursor) = drawn.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });
        self.field.update(cx, |field, _| {
            field.line = Some(line);
            field.bounds = Some(bounds);
            field.scrolled = scrolled;
        });
    }
}

/// A field with a frame and a magnifying glass.
pub fn search_box(field: &Entity<Field>, cx: &App) -> Div {
    let paint = cx.paint();
    let has_text = !field.read(cx).text().is_empty();
    let clear = field.clone();
    let focus = field.focus_handle(cx);
    row()
        .gap(px(8.))
        .h(px(36.))
        .px(px(11.))
        .rounded(paint.radius)
        .bg(paint.hover)
        .text_size(pt(14.))
        .hover({
            let selected = paint.selected;
            move |s| s.bg(selected)
        })
        // A click anywhere in the frame goes to the text.
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !focus.is_focused(window) {
                window.focus(&focus, cx);
            }
        })
        .child(Icon::Search.at(px(18.), paint.dim))
        .child(div().flex_1().min_w_0().child(field.clone()))
        .when(has_text, |s| {
            s.child(div().id("clear").cursor_pointer().child(Icon::Close.at(px(15.), paint.dim)).on_click(
                move |_, window, cx| {
                    clear.update(cx, |field, cx| {
                        let all = 0..field.text.len();
                        field.put(all, "", window, cx);
                    })
                },
            ))
        })
}

/// A field with a frame, for forms.
pub fn text_box(field: &Entity<Field>, cx: &App) -> Div {
    let paint = cx.paint();
    let focus = field.focus_handle(cx);
    row()
        .h(px(38.))
        .px(px(12.))
        .rounded(paint.radius)
        .bg(paint.hover)
        .border_1()
        .border_color(paint.line)
        .text_size(pt(14.))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !focus.is_focused(window) {
                window.focus(&focus, cx);
            }
        })
        .child(div().flex_1().min_w_0().child(field.clone()))
}
