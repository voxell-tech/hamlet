//! The update banner: a card at the bottom left of the window that
//! shows a look for an update, offers a newer release, then shows the
//! download and the restart. Its buttons only take or close what
//! `updates` found.

use bevy::app::App;
use bevy::ecs::world::World;
use bevy::ui::{PositionType, UiRect, Val, px};
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, column, row,
};
use hamlet_core::fynix::{
    ScopedExt, ViewExt, derived, every_frame, keyed,
};
use hamlet_core::overlays::OverlayAppExt;
use hamlet_core::ui::styles::{
    ICON, action, buttons, card_name, progress_bar, quoted,
    status_mark,
};
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::{AnyView, View, kinds, rules, with_cx};

use super::{Phase, Ready, Updates, dismiss, restarting, take};

/// How wide the card is.
const WIDTH: f32 = 430.0;

pub(super) fn plugin(app: &mut App) {
    app.add_overlay(12, || layer().boxed());
}

/// The banner of what the updates are doing now, or nothing.
fn layer() -> impl View {
    keyed(
        derived(|world: &World| {
            let updates = world.get_resource::<Updates>()?;
            match updates.phase(restarting(world)) {
                Phase::Idle => None,
                phase => Some(phase),
            }
        })
        .when(every_frame()),
        |phase| match phase {
            Some(phase) => card(phase.clone()).boxed(),
            None => column(()).boxed(),
        },
    )
}

/// What the card says for `phase`.
struct Words {
    mark: Glyph,
    kind: StatusKind,
    head: String,
    line: String,
    /// How much of the download is fetched, for its bar.
    fetched: Option<f32>,
    answers: Vec<AnyView>,
}

fn words(phase: Phase) -> Words {
    let mut words = Words {
        mark: Glyph::Progress,
        kind: StatusKind::Warning,
        head: String::new(),
        line: String::new(),
        fetched: None,
        answers: Vec::new(),
    };
    let current = hamlet_update::current();
    match phase {
        Phase::Idle => {}
        Phase::Checking => {
            words.head = "Checking for updates".into();
            words.line = format!("This is Hamlet {current}.");
        }
        Phase::UpToDate => {
            words.mark = Glyph::Check;
            words.kind = StatusKind::Success;
            words.head = "Hamlet is up to date".into();
            words.line = format!("{current} is the newest Hamlet.");
            words.answers = vec![close("Close")];
        }
        Phase::CheckFailed(why) => {
            words.mark = Glyph::Stop;
            words.kind = StatusKind::Danger;
            words.head = "Hamlet could not look for updates".into();
            words.line = why;
            words.answers = vec![close("Close")];
        }
        Phase::Available(offer) => {
            words.mark = Glyph::Hamlet;
            words.kind = StatusKind::Info;
            words.head = format!("Hamlet {} is out", offer.version);
            let take_it = match &offer.ready {
                Ready::File(_) => {
                    words.line = format!(
                        "This is {current}. Restart to update. \
                         Agents pause while Hamlet restarts, and \
                         carry on after."
                    );
                    (Glyph::Restore, "Restart")
                }
                Ready::Page(_) => {
                    words.line = format!(
                        "This is {current}. This copy cannot update \
                         itself. Download the new one from its page."
                    );
                    (Glyph::Globe, "Download")
                }
            };
            words.answers = vec![
                action(take_it.0, take_it.1, move |world| {
                    take(world, &offer);
                }),
                close("Later"),
            ];
        }
        Phase::Downloading(version, percent) => {
            words.head = format!("Downloading Hamlet {version}");
            words.line = format!("{percent}% fetched.");
            words.fetched = Some(f32::from(percent) / 100.0);
        }
        Phase::Restarting(version) => {
            words.head = format!("Installing Hamlet {version}");
            words.line = "Hamlet closes, then opens again.".into();
        }
        Phase::Failed(why) => {
            words.mark = Glyph::Stop;
            words.kind = StatusKind::Danger;
            words.head = "The update did not go through".into();
            words.line = why;
            words.answers = vec![close("Later")];
        }
    }
    words
}

/// A button that closes the banner.
fn close(word: &'static str) -> AnyView {
    action(Glyph::Cross, word, dismiss)
}

fn card(phase: Phase) -> impl View {
    with_cx(move |cx| {
        let theme = cx.theme();
        let space = &theme.space;
        let Words {
            mark,
            kind,
            head,
            line,
            fetched,
            answers,
        } = words(phase);
        let top = row((
            status_mark(mark, kind, ICON + 6.0),
            card_name(head, Tone::Body),
        ))
        .gap(6.0)
        .align(bevy::ui::AlignItems::Center)
        .min_width(px(0.0));
        let mut parts = vec![top.boxed(), quoted(&line).boxed()];
        if let Some(fetched) = fetched {
            parts.push(progress_bar(fetched, kind).boxed());
        }
        if !answers.is_empty() {
            parts.push(buttons(answers).boxed());
        }
        kinds::card((column(parts).gap(space.gap),))
            .status(kind)
            .width(px(WIDTH))
            .position(PositionType::Absolute)
            .inset(UiRect {
                left: px(space.panel + space.gap),
                top: Val::Auto,
                right: Val::Auto,
                bottom: px(space.bar),
            })
            .tagged(theme.shadow())
            .rules(rules::floating)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_shows_how_much_is_fetched() {
        let words = words(Phase::Downloading(
            hamlet_update::Version::new(0, 2, 0),
            40,
        ));
        assert_eq!(words.fetched, Some(0.4));
        assert!(words.answers.is_empty());
        assert!(words.head.contains("0.2.0"));
    }

    #[test]
    fn what_ended_is_closed_by_a_button() {
        for phase in [
            Phase::UpToDate,
            Phase::CheckFailed("offline".into()),
            Phase::Failed("no".into()),
        ] {
            assert_eq!(words(phase).answers.len(), 1);
        }
        assert!(words(Phase::Checking).answers.is_empty());
    }
}
