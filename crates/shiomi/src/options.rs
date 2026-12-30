//! The options of a game in groups that open and close. The page for new games shows the same ones, without those that
//! only make sense for one game.
use gpui::{
    AnyElement, App, Context, Entity, Focusable, FontWeight, Pixels, SharedString, Window, div, prelude::*, px,
};
use shiocore::{Edges, Fill, Mouse, Pointer, PointerSize, WindowSize};
use shiomi_look::{
    Icon, Painted, decimal,
    field::{Field, FieldEvent, text_box},
    menu::{Item, picker},
    parts::{Press, choices, column, pt, row, small_button},
    t, tf,
};

use crate::{
    engines, filters,
    kept::{Bar, MOST_CUT, Options, OwnScreen, Start},
    lines::{line, names, nine, place_name, quiet, tick},
    pictures,
    settings_page::write_clipboard,
    steam,
    store::{Known, Of, change, keep, set, tell, tell_bad, why},
    system,
};

pub struct Group {
    pub id: &'static str,
    /// The same group on the page for new games, which is open or closed on its own.
    pub on_new: &'static str,
    title: &'static str,
}

const fn group(id: &'static str, on_new: &'static str, title: &'static str) -> Group {
    Group { id, on_new, title }
}

pub const GROUPS: [Group; 5] = [
    group("size", "new-size", "Size and place"),
    group("mouse", "new-mouse", "Mouse pointer"),
    group("speed", "new-speed", "Speed"),
    group("bar", "new-bar", "Bar over the game"),
    group("start", "new-start", "Start"),
];

const BARS: [(Bar, &str); 3] = [(Bar::Always, "Always"), (Bar::Edge, "At the edge"), (Bar::Never, "Never")];
const SCREENS: [(u32, u32); 4] = [(1280, 720), (1600, 900), (1600, 1000), (1920, 1080)];

pub struct OptionsView {
    of: Of,
    /// Left, top, right and bottom.
    cut: [Entity<Field>; 4],
    command: Entity<Field>,
}

fn cut_of(edges: &Edges) -> [u32; 4] {
    [edges.left, edges.top, edges.right, edges.bottom]
}

impl OptionsView {
    pub fn new(of: Of, cx: &mut Context<Self>) -> Self {
        let cut = std::array::from_fn(|_| cx.new(|cx| Field::new("0", cx)));
        for (n, field) in cut.iter().enumerate() {
            cx.subscribe(field, move |me, field, event, cx| {
                if let FieldEvent::Changed = event {
                    let typed: String = field.read(cx).text().chars().filter(char::is_ascii_digit).collect();
                    let dots = typed.parse::<u32>().unwrap_or(0).min(MOST_CUT);
                    set(me.of, cx, |options| {
                        let Edges { left, top, right, bottom } = &mut options.wish.cut;
                        *[left, top, right, bottom][n] = dots;
                    })
                }
            })
            .detach();
        }
        let command = cx.new(|cx| Field::new(t("Not known yet"), cx));
        cx.subscribe(&command, |me, field, event, cx| {
            if let (FieldEvent::Changed, Of::Game(id)) = (event, me.of) {
                let typed = field.read(cx).text().to_string();
                crate::store::keep(cx, |kept| {
                    if let Some(game) = kept.game_mut(id) {
                        game.command = typed;
                    }
                })
            }
        })
        .detach();
        Self { of, cut, command }
    }

    pub fn show(&mut self, of: Of) {
        self.of = of;
    }

    /// The fields show what is kept, except where the person is typing now.
    fn fill_fields(&mut self, options: &Options, window: &Window, cx: &mut Context<Self>) {
        let put = |field: &Entity<Field>, text: String, cx: &mut Context<Self>| {
            if !field.focus_handle(cx).is_focused(window) && *field.read(cx).text() != text {
                field.update(cx, |field, cx| field.set(text, cx))
            }
        };
        for (field, dots) in self.cut.iter().zip(cut_of(&options.wish.cut)) {
            put(field, if dots == 0 { String::new() } else { dots.to_string() }, cx);
        }
        if let Of::Game(id) = self.of {
            let command = cx.store().kept.game(id).map(|game| game.command.clone()).unwrap_or_default();
            put(&self.command, command, cx);
        }
    }

    fn size(&self, options: &Options, wide: Pixels, cx: &App) -> Vec<AnyElement> {
        let (of, wish) = (self.of, &options.wish);
        let sizes = [
            (WindowSize::Auto, "As last time"),
            (WindowSize::Times(1.25), "1.25×"),
            (WindowSize::Times(1.5), "1.5×"),
            (WindowSize::Times(2.0), "2×"),
        ];
        // The person pulled at the window. That is remembered as its width.
        let now = if let WindowSize::Wide(_) = wish.window { WindowSize::Auto } else { wish.window };
        let window = choices("window", &sizes, &now, cx, move |size, _, cx| {
            set(of, cx, |options| {
                // It is remembered already.
                if size != WindowSize::Auto || !matches!(options.wish.window, WindowSize::Wide(_)) {
                    options.wish.window = size;
                }
            })
        });
        let fills = [(Fill::Keep, "Keep the shape"), (Fill::WholeSteps, "Whole steps"), (Fill::Stretch, "Stretch")];
        let fill =
            choices("fill", &fills, &wish.fill, cx, move |fill, _, cx| set(of, cx, |options| options.wish.fill = fill));
        let place = nine(wish.place, cx, move |place, _, cx| set(of, cx, |options| options.wish.place = place));
        let mut all = vec![
            line(wide, "Size as a window", "You can also pull at the edge of the window.", window, cx)
                .into_any_element(),
            line(
                wide,
                "When the screen has another shape",
                "Whole steps keep big dots even. Stretch pulls the picture out of shape.",
                fill,
                cx,
            )
            .into_any_element(),
            line(wide, "Place on the screen", "In full screen, when black edges are left.", place, cx)
                .into_any_element(),
            line(wide, "Screen for full screen", "", self.screens(options, cx), cx).into_any_element(),
        ];
        if let Of::Game(id) = of {
            let sides = ["Left", "Top", "Right", "Bottom"].iter().zip(&self.cut).map(|(name, field)| {
                let box_ = text_box(field, cx).h(px(36.)).w(px(62.)).px(px(9.));
                column().gap(px(3.)).child(quiet(t(name), cx).text_size(pt(12.))).child(box_)
            });
            let cut = row().gap(px(10.)).children(sides);
            all.push(
                line(wide, "Cut edges off", "For games with an ugly edge. In dots of the game.", cut, cx)
                    .into_any_element(),
            );
            all.extend(if shiocore::has_own_screens() {
                self.where_it_runs(id, options, wide, cx)
            } else {
                Vec::new()
            });
        }
        all
    }

    fn where_it_runs(&self, id: u64, options: &Options, wide: Pixels, cx: &App) -> Vec<AnyElement> {
        // Steam starts its games itself, so it has to ask us.
        let steam = cx.store().kept.game(id).and_then(|game| steam::number_of(&game.command));
        let name = if steam.is_some() { "Where it runs" } else { "Where it runs when Shiomi starts it" };
        let note = "On a small screen of its own nothing disturbs it, and games that grow with the screen stay small.";
        let mut all = vec![line(wide, name, note, self.own_screen(id, options, cx), cx).into_any_element()];
        let asks = steam.filter(|_| options.screen != OwnScreen::Desktop).zip(system::line_for_steam());
        all.extend(asks.map(|(number, words)| {
            let note = "Paste it into “Launch Options” of the game in Steam. Once is enough.";
            line(wide, "Line for Steam", note, line_for_steam(number, words, cx), cx).into_any_element()
        }));
        all
    }

    fn screens(&self, options: &Options, cx: &App) -> AnyElement {
        let (of, now) = (self.of, options.wish.screen.clone());
        let with_game = || SharedString::from(t("The one with the game"));
        let current = now.clone().map_or_else(with_game, Into::into);
        picker("screen", None, current, cx, move |_, cx| {
            let monitors = engines::get(cx).monitors.clone();
            let pick = |screen: Option<String>| {
                move |_: &mut Window, cx: &mut App| set(of, cx, |options| options.wish.screen = screen.clone())
            };
            let mut items = vec![Item::new(with_game(), pick(None)).chosen(now.is_none())];
            for screen in monitors {
                let note = format!("{}, {}", screen.about, pictures::size(screen.w, screen.h));
                let chosen = now.as_ref() == Some(&screen.name);
                items.push(Item::new(screen.name.clone(), pick(Some(screen.name))).note(note).chosen(chosen));
            }
            // It may only be switched off now.
            if let Some(gone) = now.clone().filter(|name| items.iter().all(|item| !item.is(name))) {
                items.push(Item::new(gone.clone(), pick(Some(gone))).chosen(true));
            }
            items
        })
        .min_w(px(210.))
        .into_any_element()
    }

    fn own_screen(&self, id: u64, options: &Options, cx: &App) -> AnyElement {
        let (of, now) = (self.of, options.screen);
        let found = cx.store().kept.game(id).and_then(|game| game.screen);
        let name = move |screen: OwnScreen| -> SharedString {
            match (screen, found) {
                (OwnScreen::Desktop, _) => t("On the desktop, as always").into(),
                (OwnScreen::Found, None) => t("On its own screen, of the best size").into(),
                (OwnScreen::Found, Some((w, h))) => tf("On its own screen, of the best size: {}×{}", &[&w, &h]).into(),
                (OwnScreen::Size(w, h), _) => tf("On its own screen: {}×{}", &[&w, &h]).into(),
            }
        };
        picker("own-screen", None, name(now), cx, move |_, _| {
            let all = [OwnScreen::Desktop, OwnScreen::Found].into_iter();
            let all = all.chain(SCREENS.map(|(w, h)| OwnScreen::Size(w, h)));
            let item = |screen: OwnScreen| {
                let act = move |_: &mut Window, cx: &mut App| set(of, cx, |options| options.screen = screen);
                Item::new(name(screen), act).chosen(screen == now)
            };
            all.map(item).collect()
        })
        .into_any_element()
    }

    fn mouse(&self, options: &Options, wide: Pixels, cx: &App) -> Vec<AnyElement> {
        let (of, now) = (self.of, options.wish.pointer);
        let change = move |cx: &mut App, act: fn(&mut Pointer, f32), value: f32| {
            set(of, cx, |options| act(&mut options.wish.pointer, value))
        };
        let sizes = [
            (PointerSize::Desktop, "As on the desktop"),
            (PointerSize::Picture, "Grows with the game"),
            (PointerSize::Times(1.5), "1.5×"),
            (PointerSize::Times(2.0), "2×"),
        ];
        let size = choices("pointer", &sizes, &now.size, cx, move |size, _, cx| {
            set(of, cx, |options| options.wish.pointer.size = size)
        });
        let edges = choices("edges", &[(true, "Smooth"), (false, "Sharp dots")], &now.smooth, cx, move |on, _, cx| {
            change(cx, |pointer, on| pointer.smooth = on > 0.0, f32::from(u8::from(on)))
        });
        let waits = [(0u32, "Never"), (1, "1 s"), (3, "3 s"), (5, "5 s")];
        let waited = now.hide_after.map_or(0, |seconds| seconds.round() as u32);
        let hide = choices("hide", &waits, &waited, cx, move |seconds, _, cx| {
            change(cx, |pointer, seconds| pointer.hide_after = (seconds > 0.0).then_some(seconds), seconds as f32)
        });
        let mouse = matches!(of, Of::Game(_)).then(|| self.what_it_does(options, wide, cx));
        let look = [
            line(wide, "Size of the pointer", "", size, cx).into_any_element(),
            line(wide, "Edges of the pointer", "When a game’s own pointer gets bigger.", edges, cx).into_any_element(),
            line(wide, "Hide it when it stands still", "", hide, cx).into_any_element(),
        ];
        mouse.into_iter().chain(look).collect()
    }

    /// Only games that already run need this, and only a few of them.
    fn what_it_does(&self, options: &Options, wide: Pixels, cx: &App) -> AnyElement {
        let of = self.of;
        let ways = [(Mouse::Auto, "Automatic"), (Mouse::Pointer, "Normal"), (Mouse::View, "3D")];
        let mouse = choices("what-mouse", &ways, &options.wish.mouse, cx, move |mouse, _, cx| {
            set(of, cx, |options| options.wish.mouse = mouse);
            // What the engine found out by itself was perhaps wrong.
            if let Of::Game(id) = of {
                keep(cx, |kept| kept.game_mut(id).into_iter().for_each(|game| game.turns = false));
            }
        });
        let note = "Normal, when a game’s own pointer is too fast. 3D, when the mouse does not turn the view.";
        line(wide, "Mouse", note, mouse, cx).into_any_element()
    }

    /// Which graphics card makes the picture bigger. With one card there is nothing to choose.
    fn card(&self, options: &Options, cx: &App) -> Option<AnyElement> {
        let (of, now, times) = (self.of, options.card.clone(), &cx.store().times);
        let name = now.as_ref().map_or(Some(t("Automatic").to_owned()), |id| {
            times.cards().find(|card| card.id == *id).map(|card| card.name.clone())
        });
        let gone = name.is_none();
        let name: SharedString = name.unwrap_or_else(|| t("A card that is gone").to_owned()).into();
        let all = picker("card", None, name.clone(), cx, move |_, cx| {
            let store = cx.store();
            let (options, seen) = match of {
                Of::Game(id) => {
                    store.kept.game(id).map_or((&store.kept.new, None), |game| (&game.options, game.seen()))
                }
                Of::New => (&store.kept.new, None),
            };
            let item = |label: SharedString, id: Option<String>| {
                let ms = filters::on_card(options, seen, id.as_deref(), store);
                let chosen = options.card == id;
                let act = move |_: &mut Window, cx: &mut App| set(of, cx, |options| options.card = id.clone());
                Item::new(label, act).note(filters::ms(ms)).chosen(chosen)
            };
            let cards = store.times.cards().map(|card| item(card.name.clone().into(), Some(card.id.clone())));
            let gone = gone.then(|| item(name.clone(), options.card.clone()));
            [item(t("Automatic").into(), None)].into_iter().chain(cards).chain(gone).collect()
        });
        (times.cards().count() > 1).then(|| all.min_w(px(210.)).into_any_element())
    }

    fn speed(&self, options: &Options, wide: Pixels, cx: &App) -> Vec<AnyElement> {
        let (of, wish) = (self.of, &options.wish);
        let lighter = tick(wide, "lighter", "Lighter filter when a film is too slow", wish.lighter, cx)
            .on_click(move |_, _, cx| set(of, cx, |options| options.wish.lighter = !options.wish.lighter));
        let limits = [(None, "No limit"), (Some(120), "120"), (Some(60), "60"), (Some(30), "30")];
        let most = choices("most", &limits, &wish.most, cx, move |most, _, cx| {
            set(of, cx, |options| options.wish.most = most)
        });
        let most = line(wide, "Most pictures a second", "Fewer pictures save power.", most, cx);
        let note = "It makes the picture bigger. Another one counts from the next start of the game.";
        let card = self.card(options, cx).map(|card| line(wide, "Graphics card", note, card, cx).into_any_element());
        [lighter.into_any_element(), most.into_any_element()].into_iter().chain(card).collect()
    }

    fn bar(&self, options: &Options, wide: Pixels, cx: &App) -> Vec<AnyElement> {
        let of = self.of;
        let full = choices("bar-full", &BARS, &options.bar_full, cx, move |bar, _, cx| {
            set(of, cx, |options| options.bar_full = bar)
        });
        let window = choices("bar-window", &BARS, &options.bar_window, cx, move |bar, _, cx| {
            set(of, cx, |options| options.bar_window = bar)
        });
        let numbers = tick(wide, "numbers", "Pictures a second in the corner", options.numbers, cx)
            .on_click(move |_, _, cx| set(of, cx, |options| options.numbers = !options.numbers));
        vec![
            line(wide, "In full screen", "", full, cx).into_any_element(),
            line(wide, "In a window", "", window, cx).into_any_element(),
            numbers.into_any_element(),
        ]
    }

    fn start(&self, options: &Options, wide: Pixels, cx: &App) -> Vec<AnyElement> {
        let of = self.of;
        let starts = [(Start::Normal, "Stay normal"), (Start::Full, "Full screen"), (Start::Window, "Bigger window")];
        let start = choices("start", &starts, &options.start, cx, move |start, _, cx| {
            set(of, cx, |options| options.start = start)
        });
        let mut all = vec![
            line(
                wide,
                "When it starts outside of Shiomi",
                "Started here, it opens in the size that you chose.",
                start,
                cx,
            )
            .into_any_element(),
        ];
        if let Of::Game(_) = of {
            let command = text_box(&self.command, cx).h(px(36.)).w(px(420.)).max_w_full();
            all.push(
                line(wide, "Start command", "Shiomi finds it when the game runs.", command, cx).into_any_element(),
            );
        }
        all
    }
}

/// With this line in its options, Steam asks us where the game shall run.
fn line_for_steam(number: u64, words: String, cx: &App) -> AnyElement {
    let paint = cx.paint();
    let shown = div().px(px(12.)).py(px(7.)).rounded(px(8.)).bg(paint.hover).text_size(pt(14.));
    // With a program that is not installed this is a long path.
    let shown = shown.max_w_full().truncate().child(words.clone());
    let copy = small_button("steam-line", t("Copy"), cx).on_click(move |_, _, cx| {
        write_clipboard(words.clone(), cx);
        tell(cx, t("The line is copied."));
    });
    let open = small_button("steam-options", t("Open them in Steam"), cx).on_click(move |_, _, cx| {
        if let Err(e) = system::launch::open(&steam::options_of(number)) {
            tell_bad(cx, tf("Steam could not be opened: {}", &[&why(&e)]));
        }
    });
    row().w_full().flex_wrap().gap(px(10.)).child(shown).child(copy).child(open).into_any_element()
}

/// What a closed group says about itself.
fn summary(id: &str, options: &Options) -> String {
    let wish = &options.wish;
    let bar = |bar: Bar| match bar {
        Bar::Always => t("always there"),
        Bar::Edge => t("at the edge"),
        Bar::Never => t("never"),
    };
    let parts: Vec<String> = match id {
        "size" => vec![
            match wish.window {
                WindowSize::Times(times) => tf("window {}×", &[&decimal(times.into(), 2)]),
                _ => t("window as last time").into(),
            },
            match wish.fill {
                Fill::Keep => String::new(),
                Fill::WholeSteps => t("whole steps").into(),
                Fill::Stretch => t("stretched").into(),
            },
            place_name(wish.place).to_lowercase(),
            if wish.cut == Edges::default() { String::new() } else { t("edges cut off").into() },
        ],
        "mouse" => vec![
            match wish.mouse {
                Mouse::Auto => String::new(),
                Mouse::Pointer => t("normal mouse").into(),
                Mouse::View => t("mouse for 3D").into(),
            },
            match wish.pointer.size {
                PointerSize::Desktop => t("as on the desktop").into(),
                PointerSize::Picture => t("grows with the game").into(),
                PointerSize::Times(times) => format!("{}×", decimal(times.into(), 2)),
            },
            wish.pointer.hide_after.map_or_else(
                || t("never hides").into(),
                |seconds| tf("hides after {} s", &[&decimal(seconds.into(), 1)]),
            ),
        ],
        "speed" => vec![
            t(if wish.lighter { "lighter filter for films" } else { "always this filter" }).into(),
            wish.most.map_or_else(|| t("no limit").into(), |most| tf("at most {} a second", &[&most])),
        ],
        "bar" => {
            let (full, window) = (bar(options.bar_full), bar(options.bar_window));
            vec![
                if full == window { full.into() } else { tf("{} in full screen, {} in a window", &[&full, &window]) },
                if options.numbers { t("numbers in the corner").into() } else { String::new() },
            ]
        }
        _ => vec![
            t(match options.start {
                Start::Normal => "stays normal outside of Shiomi",
                Start::Full => "big at once",
                Start::Window => "bigger window at once",
            })
            .into(),
        ],
    };
    let text = parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
    // Only the first letter is a big one.
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

impl Render for OptionsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let options = cx.store().options(self.of);
        self.fill_fields(&options, window, cx);
        let (paint, wide) = (cx.paint().clone(), names(window));
        let mut groups = Vec::new();
        for (n, group) in GROUPS.iter().enumerate() {
            let id = if self.of == Of::New { group.on_new } else { group.id };
            let open = cx.store().unfolded.contains(id);
            let (dim, ink) = (paint.dim, paint.ink);
            let head = row()
                .id(id)
                .press(cx)
                .aria_label(t(group.title))
                .group(id)
                .h(px(46.))
                .gap(px(20.))
                .child(div().w(wide).flex_none().font_weight(FontWeight::SEMIBOLD).child(t(group.title)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(pt(14.))
                        .text_color(dim)
                        .child(summary(group.id, &options)),
                )
                .child(
                    (if open { Icon::Up } else { Icon::Down })
                        .at(px(18.), dim)
                        .group_hover(id, move |s| s.text_color(ink)),
                )
                .on_click(move |_, _, cx| change(cx, |store, cx| store.fold(id, cx)));
            let lines = match (open, group.id) {
                (false, _) => Vec::new(),
                (_, "size") => self.size(&options, wide, cx),
                (_, "mouse") => self.mouse(&options, wide, cx),
                (_, "speed") => self.speed(&options, wide, cx),
                (_, "bar") => self.bar(&options, wide, cx),
                _ => self.start(&options, wide, cx),
            };
            let last = n + 1 == GROUPS.len();
            groups.push(
                column()
                    .border_t_1()
                    .when(last, |s| s.border_b_1())
                    .border_color(paint.line)
                    .child(head)
                    .when(open, |s| s.child(column().gap(px(16.)).pt(px(4.)).pb(px(24.)).children(lines))),
            );
        }
        column().children(groups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_group_says_what_is_chosen_in_it() {
        let mut options = Options::default();
        assert_eq!(summary("size", &options), "Window as last time · middle");
        options.wish.window = WindowSize::Times(1.25);
        options.wish.cut.left = 3;
        assert_eq!(summary("size", &options), "Window 1.25× · middle · edges cut off");
        assert_eq!(summary("bar", &options), "At the edge");
        options.bar_window = Bar::Never;
        assert_eq!(summary("bar", &options), "At the edge in full screen, never in a window");
        assert_eq!(summary("start", &options), "Stays normal outside of Shiomi");
        assert_eq!(summary("mouse", &options), "As on the desktop · never hides");
        options.wish.mouse = Mouse::View;
        assert_eq!(summary("mouse", &options), "Mouse for 3D · as on the desktop · never hides");
    }
}
