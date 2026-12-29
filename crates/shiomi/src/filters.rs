//! Names, short notes and times of all filters, for the lists.
use gpui::SharedString;
use shiocore::{Filter, Fit, Measured, Model, Step};
use shiomi_look::{t, tf};

use crate::{
    kept::{Game, Kept, Options, Own, Picked},
    store::Store,
};

/// Every ready filter with what it is good for, from light to heavy.
pub const READY: [(Picked, &str); 10] = [
    (Picked::Fit(Fit::Smooth), "Only bigger, nothing else"),
    (Picked::Fit(Fit::Dots), "For games made of big dots"),
    (Picked::Fit(Fit::Lanczos), "For very weak computers"),
    (Picked::Fit(Fit::Fsr), "For 3D games"),
    (Picked::Model(Model::CunnyFast), "For weak computers"),
    (Picked::Model(Model::Cunny4x16), "Lighter than 4x24"),
    (Picked::Model(Model::ArtcnnC4f16), "Another look"),
    (Picked::Model(Model::Cunny4x24), "Sharp, and quick enough for films"),
    (Picked::Model(Model::ArtcnnC4f32), "Another look, and sharper"),
    (Picked::Model(Model::Cunny8x32), "The sharpest"),
];
/// What stands beside "Automatic", the first line of each list.
const AUTO: &str = "4x24, or lighter where that is enough";
/// A film shows a new picture every 16 milliseconds, and the desktop also needs some of that time.
const SLOW: f32 = 12.0;

/// One line of a list.
pub struct Line {
    pub picked: Picked,
    pub name: SharedString,
    pub note: SharedString,
    pub ms: Option<f32>,
    /// Too slow for films on this computer.
    pub slow: bool,
}

/// "Automatic", the ready filters, and then those that the person built. `own`: how big the game's own picture is, because the time depends on that.
pub fn all(store: &Store, options: &Options, own: Option<(i32, i32)>) -> Vec<Line> {
    let line = |picked: Picked, note: SharedString| {
        let ms = time(&store.kept.filter(picked), own, store.times.of(options.card.as_deref()));
        let slow = ms.is_some_and(|ms| ms > SLOW);
        let note = if slow && !matches!(picked, Picked::Own(_)) { slowly(picked, note) } else { note };
        Line { picked, name: name(picked, &store.kept), note, ms, slow }
    };
    let auto = line(Picked::Auto, t(AUTO).into());
    let ready = READY.iter().map(|(picked, note)| line(*picked, t(note).into()));
    let mine = store.kept.filters.iter().map(|own| {
        let note = tf("My filter: {}", &[&steps(own)]);
        line(Picked::Own(own.id), note.into())
    });
    [auto].into_iter().chain(ready).chain(mine).collect()
}

fn slowly(picked: Picked, note: SharedString) -> SharedString {
    match picked {
        // Their notes promise the opposite.
        Picked::Auto | Picked::Model(Model::Cunny4x24) => t("Sharp, but too slow for films here").into(),
        // Its own note is too long for both.
        Picked::Model(Model::ArtcnnC4f32) => t("Another look, too slow for films").into(),
        _ => tf("{}, too slow for films", &[&note]).into(),
    }
}

pub fn fit_name(fit: Fit) -> &'static str {
    match fit {
        Fit::Lanczos => "Lanczos",
        Fit::Fsr => "FSR 1",
        Fit::Smooth => t("Soft"),
        Fit::Dots => t("Hard dots"),
    }
}

pub fn name(picked: Picked, kept: &Kept) -> SharedString {
    match picked {
        Picked::Auto => t("Automatic").into(),
        Picked::Model(model) => model.name().into(),
        // As a step of an own filter it has another name.
        Picked::Fit(Fit::Smooth) => t("None|no filter").into(),
        Picked::Fit(fit) => fit_name(fit).into(),
        Picked::Own(id) => {
            kept.own(id).map_or_else(|| t("A filter that is gone").into(), |own| own.name.clone().into())
        }
    }
}

/// For people who want to know it exactly: with the model that "Automatic" uses right now.
pub fn at_work(picked: Picked, model: Option<Model>, kept: &Kept) -> SharedString {
    match model.filter(|_| picked == Picked::Auto) {
        Some(model) => format!("{}, {}", name(picked, kept), model.name()).into(),
        None => name(picked, kept),
    }
}

/// The name of a step for people.
pub fn step_name(step: &Step) -> &'static str {
    match step {
        Step::Bigger(_) => t("Make it bigger"),
        Step::Sharper(_) => t("Sharper"),
        Step::ThinnerLines(_) => t("Thinner lines"),
        Step::LessNoise(_) => t("Less noise"),
        Step::SmoothColours(_) => t("Smooth colour steps"),
        Step::Colours(_) => t("Colours"),
        Step::Television(_) => t("Old television"),
    }
}

/// All steps of a filter in one line.
pub fn steps(own: &Own) -> String {
    let one = |step: &Step| match step {
        Step::Bigger(model) => model.name(),
        other => step_name(other),
    };
    let mut all: Vec<&str> = own.steps.iter().filter(|own| own.on).map(|own| one(&own.step)).collect();
    all.push(fit_name(own.fit));
    all.join(", ")
}

/// How many milliseconds one picture of this game needs with its own filter, on its own graphics card. `times`: how
/// many times bigger it gets, if somebody knows that.
pub fn of_game(game: &Game, times: Option<f64>, store: &Store) -> Option<f32> {
    let filter = store.kept.filter(game.options.filter).enough_for(times.unwrap_or(f64::INFINITY));
    time(&filter, game.seen(), store.times.of(game.options.card.as_deref()))
}

/// The same for another card, when it gets much bigger. `own`: how big the game's own picture is.
pub fn on_card(options: &Options, own: Option<(i32, i32)>, card: Option<&str>, store: &Store) -> Option<f32> {
    time(&store.kept.filter(options.filter), own, store.times.of(card))
}

/// How many milliseconds one picture of a game needs. Only the ready filters are measured, for a picture of 1280×720.
/// The time of the others follows from their steps.
pub fn time(filter: &Filter, own: Option<(i32, i32)>, measured: &[Measured]) -> Option<f32> {
    let find = |filter: &Filter| measured.iter().find(|one| one.filter == *filter).and_then(|one| one.ms);
    let fit = find(&Filter::fit(filter.fit))?;
    let usual = find(&Filter::fit(Fit::Lanczos))?;
    let mut dots = own.map_or(1.0, |(w, h)| w as f32 * h as f32 / (1280.0 * 720.0)).clamp(0.05, 40.0);
    let mut sum = fit;
    for step in &filter.steps {
        sum += match step {
            Step::Bigger(model) => {
                let alone = (find(&Filter::model(*model))? - usual).max(0.0) * dots;
                // Everything after it works on twice as many dots in both directions.
                dots *= 4.0;
                alone
            }
            _ => usual * dots,
        };
    }
    Some(sum)
}

/// "5.7 ms"
pub fn ms(time: Option<f32>) -> SharedString {
    match time {
        None => "–".into(),
        Some(ms) if ms < 0.1 => t("< 0.1 ms").into(),
        Some(ms) => tf("{} ms", &[&shiomi_look::decimal(ms.into(), if ms < 10.0 { 1 } else { 0 })]).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_of_an_own_filter_follows_from_its_steps() {
        let one = |filter: Filter, ms: f32| Measured { name: String::new(), filter, ms: Some(ms) };
        let measured = [one(Filter::fit(Fit::Lanczos), 0.2), one(Filter::model(Model::CunnyFast), 1.2)];
        let of = |steps: Vec<Step>, own| time(&Filter { steps, ..Filter::fit(Fit::Lanczos) }, own, &measured).unwrap();
        let big = Step::Bigger(Model::CunnyFast);
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.001, "{a} is not {b}");
        near(of(vec![big], None), 1.2);
        near(of(vec![big], Some((1280, 1440))), 2.2);
        near(of(vec![big, big], None), 5.2);
        near(of(vec![Step::Sharper(0.5), big], None), 1.4);
        assert_eq!(time(&Filter::model(Model::Cunny8x32), None, &measured), None, "not measured");
        let usual = [one(Filter::fit(Fit::Lanczos), 0.2), one(Filter::model(Model::Cunny4x24), 2.7)];
        near(time(&Filter::default(), None, &usual).unwrap(), 2.7);
    }
}
