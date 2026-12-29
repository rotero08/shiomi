//! A question on top of everything in the main window. The rest waits until it is answered. Taken from Shiorin.
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, Focusable, FontWeight, Global, Role, ScrollHandle,
    SharedString, Subscription, Window, div, prelude::*, px,
};
use shiomi_look::{
    Icon, Painted,
    field::{Field, FieldEvent, text_box},
    parts::{Press, button, column, main_button, pt, row},
    scroll, t,
};

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Answer {
    label: SharedString,
    note: Option<SharedString>,
    icon: Option<Icon>,
    main: bool,
    act: Option<Act>,
}

impl Answer {
    pub fn new(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { act: Some(Rc::new(act)), ..Self::no(label) }
    }
    /// Closes the question and does nothing.
    pub fn no(label: impl Into<SharedString>) -> Self {
        Self { label: label.into(), note: None, icon: None, main: false, act: None }
    }
    pub fn main(mut self) -> Self {
        self.main = true;
        self
    }
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}

pub struct Question {
    pub title: SharedString,
    pub text: SharedString,
    pub answers: Vec<Answer>,
}

pub struct Ask {
    open: Option<Question>,
    /// For questions that need words as an answer.
    field: Option<(Entity<Field>, Subscription)>,
    focus: FocusHandle,
    before: Option<FocusHandle>,
    scroll: ScrollHandle,
}

struct Host(Entity<Ask>);
impl Global for Host {}

/// Shows a question. Answers with a note are drawn as a list of choices, others as buttons.
pub fn ask(question: Question, window: &mut Window, cx: &mut App) {
    let host = cx.global::<Host>().0.clone();
    host.update(cx, |ask, cx| {
        if ask.open.is_none() {
            ask.before = window.focused(cx);
        }
        (ask.open, ask.field, ask.scroll) = (Some(question), None, ScrollHandle::new());
        window.focus(&ask.focus, cx);
        cx.notify();
    })
}

/// Asks for one line of text. `take` is the name of the button that takes it.
pub fn ask_text(
    title: SharedString,
    now: String,
    take: &'static str,
    act: impl Fn(String, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let field = cx.new(|cx| {
        let mut field = Field::new("", cx);
        field.set(now, cx);
        field.select_all_text(cx);
        field
    });
    let act: Act = Rc::new({
        let field = field.clone();
        move |window: &mut Window, cx: &mut App| {
            let typed = field.read(cx).text().trim().to_owned();
            if !typed.is_empty() {
                act(typed, window, cx)
            }
        }
    });
    let answer = Answer { act: Some(act.clone()), ..Answer::no(t(take)).main() };
    let answers = vec![Answer::no(t("Cancel")), answer];
    ask(Question { title, text: SharedString::default(), answers }, window, cx);
    let host = cx.global::<Host>().0.clone();
    host.update(cx, |ask, cx| {
        let heard = cx.subscribe_in(&field, window, move |me: &mut Ask, _, event, window, cx| match event {
            FieldEvent::Submitted => me.close(Some(act.clone()), window, cx),
            FieldEvent::Cancelled => me.close(None, window, cx),
            FieldEvent::Changed => {}
        });
        ask.field = Some((field.clone(), heard));
    });
    window.focus(&field.focus_handle(cx), cx);
}

/// Closes the open question without an answer, if there is one. The window asks this when Escape is pressed.
pub fn cancel(window: &mut Window, cx: &mut App) -> bool {
    let Some(host) = cx.try_global::<Host>().map(|host| host.0.clone()) else { return false };
    let open = host.read(cx).open.is_some();
    if open {
        host.update(cx, |ask, cx| ask.close(None, window, cx));
    }
    open
}

impl Ask {
    pub fn start(cx: &mut App) -> Entity<Self> {
        let (focus, scroll) = (cx.focus_handle(), ScrollHandle::new());
        let ask = cx.new(|_| Self { open: None, field: None, focus, before: None, scroll });
        cx.set_global(Host(ask.clone()));
        ask
    }

    fn close(&mut self, act: Option<Act>, window: &mut Window, cx: &mut Context<Self>) {
        (self.open, self.field) = (None, None);
        if let Some(before) = self.before.take() {
            window.focus(&before, cx);
        }
        cx.notify();
        if let Some(act) = act {
            window.defer(cx, move |window, cx| act(window, cx));
        }
    }

    /// One of several choices, with a line that explains it.
    fn choice(&self, n: usize, answer: &Answer, cx: &mut Context<Self>) -> AnyElement {
        let (paint, act) = (cx.paint().clone(), answer.act.clone());
        let hover = paint.selected;
        let note = answer.note.clone().filter(|note| !note.is_empty());
        row()
            .id(("answer", n))
            .press(cx)
            .role(Role::Button)
            .aria_label(answer.label.clone())
            .gap(px(14.))
            .px(px(15.))
            .py(px(11.))
            .rounded(paint.radius)
            .bg(paint.hover)
            .hover(move |s| s.bg(hover))
            .children(answer.icon.map(|icon| icon.at(px(24.), paint.dim)))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(answer.label.clone()))
                    .children(note.map(|note| div().text_size(pt(13.)).text_color(paint.dim).truncate().child(note))),
            )
            .on_click(cx.listener(move |me, _, window, cx| me.close(act.clone(), window, cx)))
            .into_any_element()
    }
}

impl Render for Ask {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(question) = &self.open else { return div().into_any_element() };
        let paint = cx.paint().clone();
        let (list, buttons): (Vec<Answer>, Vec<Answer>) =
            question.answers.iter().cloned().partition(|answer| answer.note.is_some());
        let (title, text) = (question.title.clone(), question.text.clone());
        let choices: Vec<_> = list.iter().enumerate().map(|(n, answer)| self.choice(n, answer, cx)).collect();
        let buttons: Vec<_> = buttons
            .into_iter()
            .enumerate()
            .map(|(n, answer)| {
                let id = ("button", n);
                let made = if answer.main {
                    main_button(id, answer.icon, answer.label.clone(), cx)
                } else {
                    button(id, answer.label.clone(), cx)
                };
                made.on_click(cx.listener(move |me, _, window, cx| me.close(answer.act.clone(), window, cx)))
            })
            .collect();
        let room = (window.viewport_size().height - px(260.)).max(px(120.));
        let heading = column()
            .gap(px(7.))
            .child(div().text_size(pt(20.)).font_weight(FontWeight::SEMIBOLD).child(title.clone()))
            .when(!text.is_empty(), |s| s.child(div().text_color(paint.dim).child(text)));
        div()
            .id("behind")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.55))
            .child(
                column()
                    .id("question")
                    .track_focus(&self.focus)
                    .role(Role::Dialog)
                    .aria_label(title)
                    .w(px(480.))
                    .max_w_full()
                    .p(px(24.))
                    .gap(px(16.))
                    .rounded(paint.radius)
                    .bg(paint.solid)
                    .border_1()
                    .border_color(paint.line)
                    .shadow_xl()
                    .child(heading)
                    .when(!choices.is_empty(), |s| {
                        let choices = column().gap(px(8.)).children(choices);
                        s.child(scroll::area_up_to("choices", &self.scroll, room, choices))
                    })
                    .children(self.field.as_ref().map(|(field, _)| text_box(field, cx)))
                    .when(!buttons.is_empty(), |s| s.child(row().justify_end().gap(px(10.)).children(buttons))),
            )
            .into_any_element()
    }
}
