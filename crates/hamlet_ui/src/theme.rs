//! The theme of the panels (docs/ui-warmth.md): one variant's
//! palette, from a family under `assets/themes/`, in the measures of
//! `assets/measures.toml`. Nothing of the panels is built until a
//! theme is shown.

mod base;
pub mod contrast;
mod derive;
mod themes;

use std::ops::Deref;
use std::time::Duration;

use bevy::app::{App, PostUpdate};
use bevy::asset::Asset;
use bevy::color::{Alpha, Color, Luminance, Mix, Srgba};
use bevy::ecs::change_detection::DetectChangesMut;
use bevy::ecs::message::{Message, Messages};
use bevy::ecs::query::{Changed, Or};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{If, Query, Res, ResMut, SystemParam};
use bevy::ecs::world::World;
use bevy::prelude::ClearColor;
use bevy::reflect::TypePath;
use bevy::state::app::AppExtStates;
use bevy::state::state::{NextState, State, States};
use bevy::text::{FontSource, FontWeight, TextColor, TextFont};
use bevy::ui::{BoxShadow, UiSystems, px};
use bevy::window::WindowTheme;
use bevy_fynix::scroll::ScrollbarStyle;
use bevy_fynix::tokens::{
    Curve, MotionTokens, SpacingTokens, SurfaceTokens, TextTokens,
    Tone,
};
use hamlet_assets::{File, Tuning, TuningPlugin, tint};
use serde::{Deserialize, Serialize};

pub use self::base::{Base, Hue, Mode};
use self::contrast::Part;
pub(crate) use self::derive::deepen;
pub use self::themes::{Theme, ThemeId, Themes, Variant, Variants};
use crate::widgets::platform::Display;

pub fn plugin(app: &mut App) {
    app.add_plugins(TuningPlugin::<Measures>::default())
        .insert_resource(Measures::designed())
        .insert_resource(Themes::shipped())
        .add_message::<ThemeChanged>()
        .init_state::<ThemeState>()
        .add_plugins((themes::plugin, weight_plugin))
        .add_systems(PostUpdate, paint_scrollbars);
}

/// How opaque a scroll bar is in the ink of the words, at rest and
/// under the pointer.
const BAR_REST: f32 = 0.28;
const BAR_HOT: f32 = 0.55;

/// Paints the scroll bars in the ink of the words, so that they show
/// on a light panel as on a dark one.
fn paint_scrollbars(
    theme: Themed,
    style: Option<ResMut<ScrollbarStyle>>,
) {
    let Some(mut style) = style else {
        return;
    };
    let ink = theme.palette.text;
    let painted = ScrollbarStyle {
        rest: ink.with_alpha(BAR_REST),
        hot: ink.with_alpha(BAR_HOT),
        ..*style
    };
    style.set_if_neq(painted);
}

/// Sets the weight of regular words by their ink; also for a window
/// that shows its theme by hand.
pub fn weight_plugin(app: &mut App) {
    app.add_systems(
        PostUpdate,
        weigh_words.before(UiSystems::Content),
    );
}

/// Sets regular words in dark ink at [`TextSizes::dark_ink_weight`],
/// and back to regular in light ink. Glyph edges blend in linear
/// light, which thins dark letters on a light ground as much as it
/// thickens light ones on a dark ground. Bold words and the display
/// face keep their weight.
fn weigh_words(
    theme: Themed,
    display: Option<Res<Display>>,
    mut words: Query<
        (&mut TextFont, &TextColor),
        Or<(Changed<TextFont>, Changed<TextColor>)>,
    >,
) {
    let heavier = FontWeight(theme.text.dark_ink_weight);
    for (mut font, ink) in &mut words {
        let display_face = match (&font.font, &display) {
            (FontSource::Handle(face), Some(display)) => {
                *face == display.0
            }
            _ => false,
        };
        // Anything below bold, so a weight tuned while the window
        // runs moves the words set at the one before.
        let plain = (FontWeight::NORMAL.0..FontWeight::BOLD.0)
            .contains(&font.weight.0);
        if display_face || !plain {
            continue;
        }
        // Dark ink reads better on white than on black.
        let dark = contrast::contrast(ink.0, Color::WHITE)
            > contrast::contrast(ink.0, Color::BLACK);
        let weight = match dark {
            true => heavier,
            false => FontWeight::NORMAL,
        };
        if font.weight != weight {
            font.weight = weight;
        }
    }
}

/// The theme, for a system: one that takes it waits for the theme to
/// load.
#[derive(SystemParam)]
pub struct Themed<'w> {
    theme: If<Res<'w, bevy_fynix::Theme<HamletTheme>>>,
}

impl Deref for Themed<'_> {
    type Target = HamletTheme;

    fn deref(&self) -> &HamletTheme {
        &self.theme.0.0
    }
}

/// Whether a theme has been shown. The panels are built on
/// [`ThemeState::Ready`], which [`show`] sets the first time.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum ThemeState {
    #[default]
    Loading,
    Ready,
}

/// The theme the panels are drawn in: one variant's palette in the
/// shared measures.
#[derive(Clone, PartialEq, Debug)]
pub struct HamletTheme {
    pub palette: Palette,
    pub text: TextSizes,
    pub space: Spacing,
    pub shadow: Fall,
    pub motion: Timing,
    pub terminal: TerminalLook,
}

/// `assets/measures.toml`: everything of the panels that is not a
/// colour.
#[derive(
    Asset, TypePath, Resource, Clone, PartialEq, Debug, Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct Measures {
    pub text: TextSizes,
    pub space: Spacing,
    pub shadow: Fall,
    pub motion: Timing,
    pub terminal: TerminalLook,
}

impl Tuning for Measures {
    const FILE: File = hamlet_assets::MEASURES;

    fn apply(&self, was: &Self, world: &mut World) {
        hamlet_assets::follow(world, was, self);
    }
}

/// Every colour of one variant, as [`Palette::derive`] makes them
/// from the fifteen colours of a theme file.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Palette {
    /// A panel's background, the darkest surface but for a text
    /// input.
    #[serde(with = "tint")]
    pub surface: Color,
    /// Text that stands back.
    #[serde(with = "tint")]
    pub text_dim: Color,
    /// A button's fill, and its fill under the pointer.
    #[serde(with = "tint")]
    pub button: Color,
    #[serde(with = "tint")]
    pub button_hover: Color,
    /// The line between two surfaces.
    #[serde(with = "tint")]
    pub border: Color,
    /// The fill of what is selected in a list, a step off the panel.
    #[serde(with = "tint")]
    pub selected: Color,
    /// The colour of text that is read.
    #[serde(with = "tint")]
    pub text: Color,
    /// Text that can be pressed.
    #[serde(with = "tint")]
    pub text_pressable: Color,
    /// A mark of the accent, between the text and the accent.
    #[serde(with = "tint")]
    pub accent_mark: Color,
    /// The accent where it fills a button or a bar under words.
    #[serde(with = "tint")]
    pub accent_fill: Color,
    /// A shape that needs only the contrast of a mark.
    #[serde(with = "tint")]
    pub mark: Color,
    /// The hairline of a card, and the highlight behind selected
    /// words in a field.
    #[serde(with = "tint")]
    pub hairline: Color,
    /// A button's fill under the pointer.
    #[serde(with = "tint")]
    pub accent_wash: Color,
    /// Text and icons that are live, wait or can be followed, a
    /// border under the pointer, and the ring of what has focus.
    #[serde(with = "tint")]
    pub accent: Color,
    /// The colour of light: a control's warmth, the lamp over a
    /// panel, the underglow, the cursor's lamp. Never read as text.
    #[serde(with = "tint")]
    pub glow: Color,
    /// The bright centre of a glow.
    #[serde(with = "tint")]
    pub glow_core: Color,
    /// A particle that rises from what was just done.
    #[serde(with = "tint")]
    pub particle: Color,
    /// The fill of a primary button, away from its glow and near
    /// it.
    #[serde(with = "tint")]
    pub primary_low: Color,
    #[serde(with = "tint")]
    pub primary_high: Color,
    /// The agents' own colour, as the world draws it.
    #[serde(with = "tint")]
    pub agent: Color,
    /// A card in a list: a shade above the panel, and no more.
    #[serde(with = "tint")]
    pub card: Color,
    /// The fill of a text input, a shade off the panel.
    #[serde(with = "tint")]
    pub input: Color,
    /// The background under code in a reply.
    #[serde(with = "tint")]
    pub code: Color,
    /// The highlight behind words selected in a message.
    #[serde(with = "tint")]
    pub text_selection: Color,
    /// The glow that gathers at the bottom of a surface.
    #[serde(with = "tint")]
    pub bottom_glow: Color,
    /// Red, for what is refused, stopped or at fault.
    #[serde(with = "tint")]
    pub red: Color,
    /// A danger button's fill.
    #[serde(with = "tint")]
    pub danger: Color,
    /// The border of a danger button at rest.
    #[serde(with = "tint")]
    pub danger_border: Color,
    /// A danger button's fill under the pointer.
    #[serde(with = "tint")]
    pub danger_hover: Color,
    /// The glow of a danger button.
    #[serde(with = "tint")]
    pub danger_glow: Color,
    /// Green, for a line put in a file.
    #[serde(with = "tint")]
    pub green: Color,
    /// The background under a line put in a file.
    #[serde(with = "tint")]
    pub green_deep: Color,
    /// The shadow under what floats, with its alpha.
    #[serde(with = "tint")]
    pub shadow: Color,
    /// What each status is drawn in.
    #[serde(skip)]
    pub status: Statuses,
    /// What each kind of word in code is drawn in.
    #[serde(skip)]
    pub syntax: Syntax,
}

/// The inks of code, one hue of the theme for each kind of word,
/// each moved until it reads on the code's grounds. Plain words take
/// the body text.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Syntax {
    /// `fn`, `if`, `return`: purple.
    pub keyword: Color,
    /// Strings: green.
    pub string: Color,
    /// Numbers and constants: orange.
    pub number: Color,
    /// Functions and methods: blue.
    pub function: Color,
    /// Types and classes: yellow.
    pub kind: Color,
    /// Tags and what is invalid: red.
    pub tag: Color,
    /// Comments: the ramp's mark, quieter than dim text, which over
    /// paper is all but the body once it reads on every fill.
    pub comment: Color,
}

impl Syntax {
    /// Each ink by name.
    pub fn named(&self) -> [(&'static str, Color); 7] {
        [
            ("keyword", self.keyword),
            ("string", self.string),
            ("number", self.number),
            ("function", self.function),
            ("kind", self.kind),
            ("tag", self.tag),
            ("comment", self.comment),
        ]
    }
}

/// How one status is drawn: its mark for icons, dots and bars, its
/// ink for words, a tinted fill with the ink to use on it, and its
/// solid form for a pill, a circle or a button, with the colour of
/// what is on it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Status {
    /// The hue kept as far as a shape needs only its contrast of a
    /// mark.
    pub mark: Color,
    /// The hue moved until words of it read.
    pub ink: Color,
    /// A plate under the ink: pale in light, deep in dark.
    pub fill: Color,
    /// The plate under the pointer.
    pub fill_hover: Color,
    pub on_fill: Color,
    pub solid: Color,
    pub on_solid: Color,
}

/// What a status means, and so which hue draws it everywhere.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StatusKind {
    /// Done: success, finished, restored, approved.
    Success,
    /// Merged into something else.
    Merged,
    /// In progress, or a warning.
    Warning,
    /// An error, a failure, danger.
    Danger,
    /// Information, a reference.
    Info,
    /// Waits for the chief.
    Attention,
    /// At rest or idle.
    Rest,
}

impl StatusKind {
    /// The tone of the words that say it: the body tone beside its
    /// mark, dim at rest, and red for a danger, which reads as text.
    pub fn words(self) -> Tone {
        match self {
            Self::Danger => Tone::Critical,
            Self::Rest => Tone::Dim,
            _ => Tone::Body,
        }
    }

    /// The tone of its mark, for an icon, a dot or a bar. A danger is
    /// red either way.
    pub fn tone(self) -> Tone {
        match self {
            Self::Success => Tone::Success,
            Self::Merged => Tone::Merged,
            Self::Warning => Tone::Warning,
            Self::Danger => Tone::Critical,
            Self::Info => Tone::Info,
            Self::Attention => Tone::Attention,
            Self::Rest => Tone::Rest,
        }
    }
}

/// Every status, each with the one meaning it has everywhere.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Statuses {
    /// Done: success, finished, restored, approved. Green.
    pub success: Status,
    /// Merged: an agent merged into another, a merge action or
    /// record. Purple.
    pub merged: Status,
    /// In progress or a warning: an agent at work, something
    /// pending, a budget near its cap. Yellow.
    pub warning: Status,
    /// An error, a failure, danger. Red.
    pub danger: Status,
    /// Information and references: a note, a tip, an id. Blue.
    pub info: Status,
    /// What needs the chief. Orange.
    pub attention: Status,
    /// At rest or idle. Neutral.
    pub rest: Status,
}

impl Statuses {
    /// How `kind` is drawn.
    pub fn get(&self, kind: StatusKind) -> &Status {
        match kind {
            StatusKind::Success => &self.success,
            StatusKind::Merged => &self.merged,
            StatusKind::Warning => &self.warning,
            StatusKind::Danger => &self.danger,
            StatusKind::Info => &self.info,
            StatusKind::Attention => &self.attention,
            StatusKind::Rest => &self.rest,
        }
    }
}

impl Palette {
    /// Every colour by name with the part it plays.
    pub fn parts(&self) -> [(&'static str, Part, Color); 33] {
        // No `..`: a new colour does not build until it has a part.
        let Self {
            surface,
            text_dim,
            button,
            button_hover,
            border,
            selected,
            text,
            text_pressable,
            accent_mark,
            accent_fill,
            mark,
            hairline,
            accent_wash,
            accent,
            glow,
            glow_core,
            particle,
            primary_low,
            primary_high,
            agent,
            card,
            input,
            code,
            text_selection,
            bottom_glow,
            red,
            danger,
            danger_border,
            danger_hover,
            danger_glow,
            green,
            green_deep,
            shadow,
            // Checked by their own pairs in `contrast::Report`.
            status: _,
            syntax: _,
        } = *self;
        [
            ("surface", Part::Panel, surface),
            ("card", Part::Panel, card),
            ("input", Part::Fill, input),
            ("code", Part::Fill, code),
            ("button", Part::Fill, button),
            ("button_hover", Part::Fill, button_hover),
            ("accent_wash", Part::Fill, accent_wash),
            ("hairline", Part::Light, hairline),
            ("selected", Part::Fill, selected),
            ("primary_low", Part::Fill, primary_low),
            ("danger", Part::Fill, danger),
            ("danger_hover", Part::Fill, danger_hover),
            ("green_deep", Part::Fill, green_deep),
            ("bottom_glow", Part::Fill, bottom_glow),
            ("text_selection", Part::Fill, text_selection),
            ("text", Part::Ink, text),
            ("text_dim", Part::Ink, text_dim),
            ("text_pressable", Part::Ink, text_pressable),
            ("accent", Part::Ink, accent),
            ("red", Part::Status, red),
            ("green", Part::Status, green),
            ("mark", Part::Mark, mark),
            ("accent_mark", Part::Mark, accent_mark),
            ("accent_fill", Part::Mark, accent_fill),
            ("danger_border", Part::Mark, danger_border),
            ("border", Part::Light, border),
            ("glow", Part::Light, glow),
            ("glow_core", Part::Light, glow_core),
            ("particle", Part::Light, particle),
            ("primary_high", Part::Light, primary_high),
            ("agent", Part::Light, agent),
            ("danger_glow", Part::Light, danger_glow),
            ("shadow", Part::Light, shadow),
        ]
    }
}

/// The sizes of the lettering.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextSizes {
    pub body: f32,
    /// Notes, buttons, tabs, breadcrumbs and the names of a panel's
    /// parts. The least size of any lettering.
    pub small: f32,
    /// A menu's title and a card's, never below the body.
    pub heading: f32,
    /// The name at the head of a page.
    pub title: f32,
    /// The space between the letters of the display face, where they
    /// are capitals.
    pub tracking: f32,
    /// The weight of regular words in dark ink, above the regular
    /// 400, so dark words on a light ground read as solid as light
    /// words on a dark one.
    pub dark_ink_weight: u16,
}

/// The gaps, heights and corners of the panels.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spacing {
    pub gap: f32,
    /// The height of a row.
    pub row: f32,
    /// The corners, from small to soft: a chip or a key; a control
    /// or a row; a card in a panel; a panel's frame; what floats, a
    /// menu, a toast or a card over the world. A corner inset in
    /// another by less than a gap is the outer one less the inset.
    pub round_small: f32,
    pub round: f32,
    pub round_card: f32,
    pub round_panel: f32,
    pub soft: f32,
    pub divider: f32,
    /// How far either side of a divider the pointer takes hold of
    /// it.
    pub divider_grip: f32,
    pub tab_padding: f32,
    /// The width of a control's frame and a card's.
    pub border: f32,
    /// The space inside a panel, around its content.
    pub panel: f32,
    /// The space between the parts of a panel.
    pub section: f32,
    /// The space inside a card, across and down.
    pub card_padding_x: f32,
    pub card_padding_y: f32,
    /// The space inside a chip, across and down.
    pub chip_padding_x: f32,
    pub chip_padding_y: f32,
    /// The space down inside a row of a list.
    pub row_padding: f32,
    /// The height of the menu bar, and the space at its ends.
    pub bar: f32,
    pub bar_padding: f32,
    /// The space at each side of a menu's title.
    pub title_padding: f32,
    /// The least width of an open menu, and the space between an
    /// entry's words and its keys.
    pub menu_width: f32,
    pub menu_gap: f32,
    /// The space after a status icon, before its words.
    pub status_icon_gap: f32,
    /// The widest a page of Settings is drawn, and its table of
    /// models, whose columns need more.
    pub page_width: f32,
    pub table_width: f32,
    /// The widest a chat's transcript and its composer are drawn,
    /// so that its lines stay a length that reads.
    pub thread_width: f32,
    /// The widest a card over the panels is drawn, and the space
    /// inside it.
    pub overlay_width: f32,
    pub overlay_padding: f32,
    /// The least height of a tab within a panel, and the line under
    /// the one shown.
    pub tab_height: f32,
    pub underline: f32,
    /// The share of a panel's height its background keeps before it
    /// shifts toward the bottom glow.
    pub bottom_start: f32,
    /// The width and height of a switch's track, and the space
    /// between its frame and its knob.
    pub switch_width: f32,
    pub switch_height: f32,
    pub switch_inset: f32,
    /// The space between the bar's edge and the desks' track,
    /// between the track's frame and its segments, and the track's
    /// corner. A segment's corner follows the track's.
    pub track_inset: f32,
    pub track_padding: f32,
    pub track_radius: f32,
    /// The height of the line that sets the track apart from the
    /// menus.
    pub track_divider: f32,
}

/// How far the shadow under what floats falls, and how softly. Its
/// colour is the palette's.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fall {
    /// How far below what floats it falls.
    pub drop: f32,
    pub blur: f32,
}

/// How long the panels take to move.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timing {
    /// A control answering the hand.
    pub interact: f32,
    /// Something opening or folding away.
    pub expand: f32,
}

/// The look of a terminal.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalLook {
    /// The size of its lettering, in logical pixels.
    pub size: f32,
    /// The height of a row, as a multiple of `size`.
    pub line: f32,
    /// The room between its edges and its cells, in logical pixels.
    pub margin: f32,
    /// The width of the list of terminals beside it, in logical
    /// pixels.
    pub list: f32,
    /// The seconds a new size is held before the terminal takes it.
    pub settle: f32,
    /// Text with no colour of its own.
    #[serde(with = "tint")]
    pub foreground: Color,
    /// Behind text with no colour of its own.
    #[serde(with = "tint")]
    pub background: Color,
    #[serde(with = "tint")]
    pub cursor: Color,
    /// Behind the cells chosen with the pointer.
    #[serde(with = "tint")]
    pub selection: Color,
    #[serde(with = "tint")]
    pub black: Color,
    #[serde(with = "tint")]
    pub red: Color,
    #[serde(with = "tint")]
    pub green: Color,
    #[serde(with = "tint")]
    pub yellow: Color,
    #[serde(with = "tint")]
    pub blue: Color,
    #[serde(with = "tint")]
    pub magenta: Color,
    #[serde(with = "tint")]
    pub cyan: Color,
    #[serde(with = "tint")]
    pub white: Color,
    #[serde(with = "tint")]
    pub bright_black: Color,
    #[serde(with = "tint")]
    pub bright_red: Color,
    #[serde(with = "tint")]
    pub bright_green: Color,
    #[serde(with = "tint")]
    pub bright_yellow: Color,
    #[serde(with = "tint")]
    pub bright_blue: Color,
    #[serde(with = "tint")]
    pub bright_magenta: Color,
    #[serde(with = "tint")]
    pub bright_cyan: Color,
    #[serde(with = "tint")]
    pub bright_white: Color,
}

impl TerminalLook {
    /// One of the 16 colours programs name by number: black to white,
    /// then their bright forms.
    pub fn ansi(&self, index: u8) -> Color {
        [
            self.black,
            self.red,
            self.green,
            self.yellow,
            self.blue,
            self.magenta,
            self.cyan,
            self.white,
            self.bright_black,
            self.bright_red,
            self.bright_green,
            self.bright_yellow,
            self.bright_blue,
            self.bright_magenta,
            self.bright_cyan,
            self.bright_white,
        ][usize::from(index % 16)]
    }
}

/// Another theme is shown than the one the panels were built with.
/// Fynix lends [`bevy_fynix::Theme`] out each update, which marks it
/// changed, so this is how a change is told.
#[derive(Message, Clone, Copy, Debug)]
pub struct ThemeChanged;

/// Shows `theme`, for the views and the window behind them, and the
/// first time lets the panels be built. A theme equal to the shown
/// one changes nothing.
pub fn show(world: &mut World, theme: HamletTheme) {
    let shown =
        world.get_resource::<bevy_fynix::Theme<HamletTheme>>();
    if shown.is_some_and(|shown| shown.0 == theme) {
        return;
    }
    world.insert_resource(ClearColor(theme.background()));
    world.insert_resource(bevy_fynix::Theme(theme));
    // A bare test app has neither.
    if world.contains_resource::<Messages<ThemeChanged>>() {
        world.write_message(ThemeChanged);
    }
    if world
        .get_resource::<State<ThemeState>>()
        .is_some_and(|state| *state.get() == ThemeState::Loading)
    {
        world
            .resource_mut::<NextState<ThemeState>>()
            .set(ThemeState::Ready);
    }
}

impl HamletTheme {
    pub fn new(palette: Palette, measures: &Measures) -> Self {
        let Measures {
            text,
            space,
            shadow,
            motion,
            terminal,
        } = measures.clone();
        Self {
            palette,
            text,
            space,
            shadow,
            motion,
            terminal,
        }
    }

    /// Hamlet's dark variant in the designed measures.
    pub fn designed() -> Self {
        let hamlet = themes::hamlet();
        let palette =
            hamlet.variants.get(WindowTheme::Dark).palette.clone();
        Self::new(palette, &Measures::designed())
    }

    /// The window background, behind the panels.
    pub fn background(&self) -> Color {
        self.palette.surface
    }

    /// The shadow of what floats.
    pub fn shadow(&self) -> BoxShadow {
        let shadow = &self.shadow;
        BoxShadow::new(
            self.palette.shadow,
            px(0.0),
            px(shadow.drop),
            px(0.0),
            px(shadow.blur),
        )
    }
}

impl TextTokens for HamletTheme {
    fn tone(&self, tone: Tone) -> Color {
        let palette = &self.palette;
        match tone {
            Tone::Body => palette.text,
            Tone::Dim => palette.text_dim,
            // Pressable text.
            Tone::Faint => palette.text_pressable,
            Tone::Accent => palette.accent,
            Tone::OnAccent => contrast::clearer(
                palette.surface,
                palette.text,
                palette.accent_fill,
            ),
            Tone::Critical => palette.status.danger.ink,
            Tone::Success => palette.status.success.mark,
            Tone::Merged => palette.status.merged.mark,
            Tone::Warning => palette.status.warning.mark,
            Tone::Info => palette.status.info.mark,
            Tone::Attention => palette.status.attention.mark,
            Tone::Rest => palette.status.rest.mark,
            Tone::Reference => palette.status.info.ink,
            Tone::OnSolid => palette.status.success.on_solid,
            Tone::SuccessText => palette.status.success.ink,
            Tone::MergedText => palette.status.merged.ink,
            Tone::WarningText => palette.status.warning.ink,
        }
    }

    fn body_size(&self) -> f32 {
        self.text.body
    }

    fn small_size(&self) -> f32 {
        self.text.small
    }
}

impl SurfaceTokens for HamletTheme {
    fn fill(&self) -> Color {
        self.palette.button_hover
    }

    fn hover(&self) -> Color {
        self.palette.button
    }

    fn pressed(&self) -> Color {
        self.palette.button_hover.mix(&self.palette.selected, 0.5)
    }

    /// The tab in front has no fill of its own: the light rising from
    /// its underline is what marks it. Clear of the hover colour, so
    /// that a fill fading to or from it passes through no black.
    fn current(&self) -> Color {
        self.palette.button.with_alpha(0.0)
    }

    fn panel(&self) -> Color {
        self.palette.surface
    }

    fn hairline(&self) -> Color {
        // Firmer than the border of a card: an input's edge and a
        // slider's groove are what find them.
        self.palette.border.mix(&self.palette.mark, HAIRLINE_FIRM)
    }

    /// The edge of a field and of a slider's groove: found at a
    /// glance, where a divider is a quiet line.
    fn edge(&self) -> Color {
        let (border, mark) = (self.palette.border, self.palette.mark);
        (0..=20)
            .map(|step| {
                EDGE_FIRM + (1.0 - EDGE_FIRM) * step as f32 / 20.0
            })
            .map(|share| border.mix(&mark, share))
            .find(|edge| {
                contrast::contrast(*edge, self.palette.input)
                    >= EDGE_NEED
                    && contrast::contrast(*edge, self.palette.surface)
                        >= EDGE_NEED
            })
            .unwrap_or(mark)
    }

    /// A slider's groove, from a button toward the edge of a field
    /// until an unfilled track stands out from the panel as a
    /// control's edge does.
    fn groove(&self) -> Color {
        let (fill, edge) = (self.palette.button_hover, self.edge());
        (0..=20)
            .map(|step| GROOVE + (1.0 - GROOVE) * step as f32 / 20.0)
            .map(|share| fill.mix(&edge, share))
            .find(|groove| {
                contrast::contrast(*groove, self.palette.surface)
                    >= EDGE_NEED
            })
            .unwrap_or(edge)
    }

    /// A menu row under the pointer: the card a popup is drawn on,
    /// toward the border until the row stands out from it.
    fn menu_hover(&self) -> Color {
        let (card, border) = (self.palette.card, self.palette.border);
        (0..=20)
            .map(|step| step as f32 / 20.0)
            .map(|share| card.mix(&border, share))
            .find(|row| {
                contrast::contrast(*row, card) >= MENU_HOVER_NEED
            })
            .unwrap_or(border)
    }

    fn selection(&self) -> Color {
        self.palette.hairline
    }

    #[expect(
        clippy::misnamed_getters,
        reason = "fynix's accent is a fill; the palette's is an ink"
    )]
    fn accent(&self) -> Color {
        self.palette.accent_fill
    }

    /// The accent fill under the pointer, moved away from the
    /// on-accent tone so its words keep their contrast.
    fn accent_hover(&self) -> Color {
        self.away_from_on_accent(0.08)
    }

    fn accent_pressed(&self) -> Color {
        self.away_from_on_accent(0.1)
    }
}

/// How far above [`contrast::TEXT`] the words of an empty field are
/// held.
const HINT_MARGIN: f32 = 2.8;
/// How far the hairline is from the border toward the mark.
const HAIRLINE_FIRM: f32 = 0.35;
/// How far the edge of a control is from the border toward the
/// mark: far enough to read against the panel at about 3:1, and
/// still short of the mark's edge under the pointer.
const EDGE_FIRM: f32 = 0.7;
/// The contrast an edge has against a field's fill and the panel at
/// least, in every theme: more firmness is added until it has it.
const EDGE_NEED: f32 = 3.0;
/// The contrast a menu row under the pointer has against the menu.
const MENU_HOVER_NEED: f32 = 1.3;
/// How far the groove of a slider is from the button's fill toward
/// the edge of a field, before more is added for its contrast.
const GROOVE: f32 = 0.6;
/// How opaque the work behind a reply is over a dark panel and over
/// paper, where a fade washes out sooner.
const QUIET: [f32; 2] = [0.5, 0.7];

impl HamletTheme {
    /// How opaque the work behind a reply is drawn, so it blends into
    /// the panel in its own colours.
    pub fn quiet_opacity(&self) -> f32 {
        let palette = &self.palette;
        let [dark, light] = QUIET;
        if contrast::light(palette.surface)
            < contrast::light(palette.text)
        {
            dark
        } else {
            light
        }
    }

    /// How opaque the words of an empty field are: as faint as dim
    /// text can be while it still reads on the field.
    pub fn hint_opacity(&self) -> f32 {
        (0..=100)
            .map(|step| step as f32 / 100.0)
            // Above the need by enough that thin, antialiased letters
            // still meet it on screen.
            .find(|&opacity| {
                contrast::contrast(
                    self.hint(opacity),
                    self.palette.input,
                ) >= contrast::TEXT + HINT_MARGIN
            })
            .unwrap_or(1.0)
    }

    /// Dim text at `opacity` as seen on a field.
    pub(crate) fn hint(&self, opacity: f32) -> Color {
        let ground = Srgba::from(self.palette.input);
        ground
            .mix(&Srgba::from(self.palette.text_dim), opacity)
            .into()
    }

    fn away_from_on_accent(&self, by: f32) -> Color {
        let accent = self.accent();
        if contrast::light(self.tone(Tone::OnAccent))
            < contrast::light(accent)
        {
            accent.lighter(by)
        } else {
            accent.darker(by)
        }
    }
}

impl SpacingTokens for HamletTheme {
    fn gap(&self) -> f32 {
        self.space.gap
    }

    fn row(&self) -> f32 {
        self.space.row
    }

    fn radius(&self) -> f32 {
        self.space.round
    }

    fn divider(&self) -> f32 {
        self.space.divider
    }

    fn divider_grip(&self) -> f32 {
        self.space.divider_grip
    }

    fn tab_padding(&self) -> f32 {
        self.space.tab_padding
    }

    fn menu_radius(&self) -> f32 {
        self.space.soft
    }

    fn menu_item_radius(&self) -> f32 {
        self.space.soft - self.menu_padding()
    }

    fn dock_radius(&self) -> f32 {
        self.space.round_panel
    }

    fn dock_border(&self) -> f32 {
        self.space.border
    }
}

/// A curve `seconds` long that eases out: quick to answer, gentle to
/// land.
fn eased_out(seconds: f32) -> Curve {
    Curve {
        duration: Duration::from_secs_f32(seconds),
        ease: |t| 1.0 - (1.0 - t) * (1.0 - t),
    }
}

impl MotionTokens for HamletTheme {
    fn interact(&self) -> Curve {
        eased_out(self.motion.interact)
    }

    fn expand(&self) -> Curve {
        eased_out(self.motion.expand)
    }
}
