//! What the player wants. Plain data, the same on every system. Every field has a default, so an older or newer program
//! still understands a saved wish.
use serde::{Deserialize, Serialize};

/// How the player wants the picture. It can change at any time during the game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wish {
    /// Off: the game's own picture, dot for dot, as if we were not there.
    pub on: bool,
    pub filter: Filter,
    /// 0 to 1: how much the finished picture is sharpened at the very end.
    pub sharpness: f32,
    /// On the whole screen, otherwise in a window. Counts only while `on` is true.
    pub full_screen: bool,
    pub window: WindowSize,
    pub fill: Fill,
    /// Where the picture stands when there is room left on the screen.
    pub place: Place,
    /// Name of the desktop's screen for full screen, as in `Event::Screens`. None: the one where the window is.
    pub screen: Option<String>,
    /// Dots of the game's picture that are cut off, for example an old menu bar.
    pub cut: Edges,
    pub mouse: Mouse,
    pub pointer: Pointer,
    /// A lighter filter takes over while the picture moves too fast for the chosen one.
    pub lighter: bool,
    /// Never more pictures a second than this. The game draws less often too, so this saves work.
    pub most: Option<u32>,
    /// The desktop does not turn the screen off while the picture is big and in front.
    pub awake: bool,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            on: false,
            filter: Filter::default(),
            sharpness: 0.0,
            full_screen: true,
            window: WindowSize::Auto,
            fill: Fill::Keep,
            place: Place::default(),
            screen: None,
            cut: Edges::default(),
            mouse: Mouse::default(),
            pointer: Pointer::default(),
            lighter: true,
            most: None,
            awake: true,
        }
    }
}

/// How big the picture is while it stands in a window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowSize {
    /// As big as it fits well on the screen.
    #[default]
    Auto,
    /// So many times the game's own picture.
    Times(f32),
    /// This wide, in dots of the screen. The height follows from the game's proportions.
    Wide(u32),
}

/// What happens when the picture does not have the shape of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fill {
    /// Keeps the proportions, the rest is black.
    #[default]
    Keep,
    /// Only 1, 2, 3 … times as big, for games made of big dots. The rest is black.
    WholeSteps,
    /// Fills everything and pulls the picture out of shape.
    Stretch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Start,
    #[default]
    Middle,
    End,
}

/// One of nine places: left, middle or right, and top, middle or bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub across: Side,
    pub down: Side,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edges {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// What the mouse does while the game shows no pointer. It only counts for a picture above a running game: nobody can
/// ask that game what it needs, so the engine has to guess. A game on our own screen gets everything anyway.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mouse {
    /// The engine finds out by itself whether the game turns its view.
    #[default]
    Auto,
    /// It is always a pointer. For games that draw their own one and hold it in their window: they look like a 3D game.
    Pointer,
    /// It turns the view, as in 3D games. For those that the engine does not recognize.
    View,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pointer {
    pub size: PointerSize,
    /// Smooth edges when the pointer is enlarged, otherwise sharp dots.
    pub smooth: bool,
    /// Hide it after so many seconds without moving.
    pub hide_after: Option<f32>,
}

impl Default for Pointer {
    fn default() -> Self {
        Self { size: PointerSize::Desktop, smooth: true, hide_after: None }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerSize {
    /// As big as everywhere on the desktop.
    #[default]
    Desktop,
    /// It grows with the picture.
    Picture,
    Times(f32),
}

/// A filter is a list of steps, from the game's picture to the one on the screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    /// Missing in a file means: no steps. Only a missing filter means the default one.
    #[serde(default)]
    pub steps: Vec<Step>,
    /// Brings the picture to the exact size at the end.
    #[serde(default)]
    pub fit: Fit,
    /// Nobody chose this one by hand. So a lighter one may do the work while the picture is hardly made bigger, see
    /// `enough_for`.
    #[serde(default)]
    pub auto: bool,
}

/// Up to so many times bigger nobody can see which of two neighbouring models drew the picture. In five pictures of
/// games they were less than 1 of 255 apart.
const HARDLY: f64 = 1.1;

impl Default for Filter {
    fn default() -> Self {
        Self { auto: true, ..Self::model(Model::Cunny4x24) }
    }
}

/// Strengths go from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Twice as big, drawn by a trained model.
    Bigger(Model),
    Sharper(f32),
    ThinnerLines(f32),
    LessNoise(f32),
    /// Smooths steps in skies and other soft areas.
    SmoothColours(f32),
    Colours(Colours),
    /// Lines and glow of an old television.
    Television(f32),
}

/// 1 changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colours {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub gamma: f32,
}

impl Default for Colours {
    fn default() -> Self {
        Self { brightness: 1.0, contrast: 1.0, saturation: 1.0, gamma: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Model {
    CunnyFast,
    Cunny4x16,
    Cunny4x24,
    Cunny8x32,
    ArtcnnC4f16,
    ArtcnnC4f32,
}

impl Model {
    /// Lightest first.
    pub const ALL: [Model; 6] =
        [Self::CunnyFast, Self::Cunny4x16, Self::ArtcnnC4f16, Self::Cunny4x24, Self::ArtcnnC4f32, Self::Cunny8x32];

    pub fn name(self) -> &'static str {
        match self {
            Self::CunnyFast => "CuNNy fast",
            Self::Cunny4x16 => "CuNNy 4x16",
            Self::Cunny4x24 => "CuNNy 4x24",
            Self::Cunny8x32 => "CuNNy 8x32",
            Self::ArtcnnC4f16 => "ArtCNN C4F16",
            Self::ArtcnnC4f32 => "ArtCNN C4F32",
        }
    }

    /// The work for one picture, compared with the other models: milliseconds for 1280x720 on an RTX 4070 for laptops.
    pub fn weight(self) -> f32 {
        match self {
            Self::CunnyFast => 0.7,
            Self::Cunny4x16 => 2.3,
            Self::ArtcnnC4f16 => 3.5,
            Self::Cunny4x24 => 4.2,
            Self::ArtcnnC4f32 => 21.8,
            Self::Cunny8x32 => 22.8,
        }
    }

    /// The next lighter model of the same kind, for pictures that move too fast.
    pub fn lighter(self) -> Option<Model> {
        match self {
            Self::Cunny8x32 => Some(Self::Cunny4x24),
            Self::Cunny4x24 => Some(Self::Cunny4x16),
            Self::Cunny4x16 => Some(Self::CunnyFast),
            Self::CunnyFast => None,
            Self::ArtcnnC4f32 => Some(Self::ArtcnnC4f16),
            Self::ArtcnnC4f16 => Some(Self::Cunny4x16),
        }
    }
}

/// How a picture is brought to an exact size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Clear and quick.
    #[default]
    Lanczos,
    /// Soft and the quickest, as most programs do it.
    Smooth,
    /// Every dot of the game becomes a sharp block.
    Dots,
    /// FSR 1 by AMD, made for 3D games.
    Fsr,
}

impl Filter {
    pub fn model(model: Model) -> Self {
        Self { steps: vec![Step::Bigger(model)], fit: Fit::Lanczos, auto: false }
    }
    pub fn fit(fit: Fit) -> Self {
        Self { steps: Vec::new(), fit, auto: false }
    }
    /// What has to work when the picture gets so many times bigger. A filter that somebody chose by hand stays as it
    /// is. Otherwise the graphics card does not have to do more than people can see.
    pub fn enough_for(&self, times: f64) -> Self {
        let enough = if !self.auto || times > HARDLY {
            self.clone()
        } else if times > 1.0 {
            self.lighter().unwrap_or_else(|| self.clone())
        } else {
            // Nothing gets bigger, and nothing is better than the game's own dots.
            let steps = self.steps.iter().filter(|step| !matches!(step, Step::Bigger(_))).copied();
            Self { steps: steps.collect(), ..self.clone() }
        };
        Self { auto: false, ..enough }
    }
    /// The same filter with the next lighter models. None: there is nothing lighter.
    pub fn lighter(&self) -> Option<Self> {
        let mut found = false;
        let steps = self.steps.iter().filter_map(|step| match step {
            Step::Bigger(model) => {
                found = true;
                model.lighter().map(Step::Bigger)
            }
            other => Some(*other),
        });
        let steps = steps.collect();
        found.then_some(Self { steps, ..self.clone() })
    }
    /// This filter and all lighter ones after it. The last one is plain and quick everywhere.
    pub fn chain(&self) -> Vec<Self> {
        std::iter::successors(Some(self.clone()), Self::lighter).collect()
    }
    /// The trained models in it.
    pub fn models(&self) -> impl Iterator<Item = Model> {
        self.steps.iter().filter_map(|step| if let Step::Bigger(model) = step { Some(*model) } else { None })
    }
    /// A short name for people.
    pub fn name(&self) -> &'static str {
        self.models().next().map_or("a plain filter", Model::name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wish_survives_the_way_through_a_file() {
        let mut wish = Wish { on: true, window: WindowSize::Times(1.5), most: Some(60), ..Wish::default() };
        wish.filter.steps.push(Step::Sharper(0.3));
        wish.filter.steps.push(Step::Colours(Colours { gamma: 1.1, ..Colours::default() }));
        let text = serde_json::to_string(&wish).unwrap();
        assert_eq!(serde_json::from_str::<Wish>(&text).unwrap(), wish);
    }

    #[test]
    fn missing_fields_get_their_default() {
        let wish: Wish = serde_json::from_str(r#"{"on":true}"#).unwrap();
        assert_eq!(wish, Wish { on: true, ..Wish::default() });
        let wish: Wish = serde_json::from_str(r#"{"filter":{"fit":"dots"}}"#).unwrap();
        assert_eq!(wish.filter, Filter::fit(Fit::Dots));
    }

    #[test]
    fn a_picture_that_is_hardly_made_bigger_needs_less() {
        let auto = Filter::default();
        for (times, enough) in [
            (3.0, Filter::model(Model::Cunny4x24)),
            (1.11, Filter::model(Model::Cunny4x24)),
            (1.1, Filter::model(Model::Cunny4x16)),
            (1.003, Filter::model(Model::Cunny4x16)),
            (1.0, Filter::fit(Fit::Lanczos)),
            (0.5, Filter::fit(Fit::Lanczos)),
        ] {
            assert_eq!(auto.enough_for(times), enough, "{times} times");
        }
        let mut own = Filter { auto: true, ..Filter::fit(Fit::Fsr) };
        own.steps = vec![Step::Sharper(0.3), Step::Bigger(Model::CunnyFast)];
        assert_eq!(own.enough_for(0.9).steps, [Step::Sharper(0.3)], "its other steps still do something");
        assert_eq!(own.enough_for(0.9).fit, Fit::Fsr);
    }

    #[test]
    fn a_filter_that_was_chosen_by_hand_stays() {
        let (chosen, auto) = (Filter::model(Model::Cunny4x24), Filter::default());
        assert!([0.5, 1.0, 1.05, 2.0].iter().all(|times| chosen.enough_for(*times) == chosen));
        assert_ne!(chosen, auto);
        let text = serde_json::to_string(&auto).unwrap();
        assert_eq!(serde_json::from_str::<Filter>(&text).unwrap(), auto);
        // Written by hand, or by a program that does not know the word yet.
        let named: Filter = serde_json::from_str(r#"{"steps":[{"bigger":"cunny4x24"}],"fit":"lanczos"}"#).unwrap();
        assert_eq!(named, chosen);
        assert!(serde_json::from_str::<Wish>("{}").unwrap().filter.auto, "nobody said anything about a filter");
    }

    #[test]
    fn every_filter_gets_lighter_until_only_lanczos_is_left() {
        for model in Model::ALL {
            let mut filter = Filter::model(model);
            for _ in 0..10 {
                match filter.lighter() {
                    Some(next) => filter = next,
                    None => break,
                }
            }
            assert_eq!(filter, Filter::fit(Fit::Lanczos), "{model:?}");
        }
    }
}
