//! The web IDE drawn in the window's theme: each of VS Code's
//! colours taken from the role Hamlet's panels give the same part.

use std::collections::BTreeMap;

use bevy::color::{Alpha, Color, ColorToComponents, LinearRgba};
use hamlet_core::fynix::tokens::{SurfaceTokens, TextTokens, Tone};
use hamlet_core::protocol::client::{TokenColor, WebIdeTheme};
use hamlet_core::ui::theme::HamletTheme;

/// The web IDE's colours in `theme`.
pub(super) fn of(theme: &HamletTheme) -> WebIdeTheme {
    WebIdeTheme {
        dark: dark(theme),
        colors: colors(theme)
            .into_iter()
            .map(|(name, colour)| (name.to_owned(), hex(colour)))
            .collect(),
        tokens: tokens(theme),
    }
}

/// Whether the panels are lit words on a dark ground.
fn dark(theme: &HamletTheme) -> bool {
    let light = |colour: Color| {
        LinearRgba::from(colour)
            .to_vec3()
            .dot([0.2126, 0.7152, 0.0722].into())
    };
    light(theme.palette.text) > light(theme.palette.surface)
}

fn hex(colour: Color) -> String {
    colour.to_srgba().to_hex().to_lowercase()
}

fn colors(theme: &HamletTheme) -> BTreeMap<&'static str, Color> {
    let p = &theme.palette;
    let status = &p.status;
    let none = Color::NONE;
    // The panel the IDE sits in, and the card its editor is.
    let (panel, editor) = (p.surface, p.card);
    let (text, dim, faint) = (p.text, p.text_dim, p.mark);
    let line = p.hairline;
    let edge = theme.edge();
    let row = theme.menu_hover();
    let on_accent = theme.tone(Tone::OnAccent);
    let link = status.info.ink;
    let hint = dim.with_alpha(theme.hint_opacity());
    let found = p.glow;
    let terminal = &theme.terminal.ansi;
    BTreeMap::from([
        ("foreground", text),
        ("descriptionForeground", dim),
        ("disabledForeground", faint),
        ("errorForeground", status.danger.ink),
        ("focusBorder", p.accent_fill),
        ("widget.shadow", p.shadow),
        ("widget.border", p.border),
        ("selection.background", p.text_selection),
        ("icon.foreground", dim),
        ("sash.hoverBorder", p.accent_fill),
        ("toolbar.hoverBackground", p.button_hover),
        ("textLink.foreground", link),
        ("textLink.activeForeground", p.accent),
        ("textCodeBlock.background", p.code),
        ("textBlockQuote.background", p.code),
        ("textBlockQuote.border", p.border),
        ("textSeparator.foreground", p.border),
        ("textPreformat.foreground", text),
        ("textPreformat.background", p.code),
        // The editor.
        ("editor.background", editor),
        ("editor.foreground", text),
        ("editorGutter.background", editor),
        ("editorLineNumber.foreground", faint),
        ("editorLineNumber.activeForeground", dim),
        ("editorCursor.foreground", p.accent),
        ("editor.selectionBackground", p.text_selection),
        (
            "editor.inactiveSelectionBackground",
            p.text_selection
                .with_alpha(p.text_selection.alpha() * 0.5),
        ),
        (
            "editor.selectionHighlightBackground",
            p.button_hover.with_alpha(0.6),
        ),
        (
            "editor.wordHighlightBackground",
            p.button_hover.with_alpha(0.5),
        ),
        (
            "editor.wordHighlightStrongBackground",
            p.button_hover.with_alpha(0.7),
        ),
        ("editor.findMatchBackground", found.with_alpha(0.45)),
        (
            "editor.findMatchHighlightBackground",
            found.with_alpha(0.25),
        ),
        ("editor.lineHighlightBackground", text.with_alpha(0.05)),
        ("editor.lineHighlightBorder", none),
        ("editorIndentGuide.background1", line),
        ("editorIndentGuide.activeBackground1", faint),
        ("editorWhitespace.foreground", p.border),
        // Brackets in pairs, in the theme's hues as code is.
        ("editorBracketHighlight.foreground1", p.syntax.kind),
        ("editorBracketHighlight.foreground2", p.syntax.keyword),
        ("editorBracketHighlight.foreground3", p.syntax.function),
        ("editorBracketHighlight.foreground4", p.syntax.kind),
        ("editorBracketHighlight.foreground5", p.syntax.keyword),
        ("editorBracketHighlight.foreground6", p.syntax.function),
        (
            "editorBracketHighlight.unexpectedBracket.foreground",
            p.syntax.tag,
        ),
        ("editorBracketMatch.background", p.button_hover),
        ("editorBracketMatch.border", p.accent_fill),
        ("editorLink.activeForeground", link),
        ("editorError.foreground", status.danger.mark),
        ("editorWarning.foreground", status.warning.mark),
        ("editorInfo.foreground", status.info.mark),
        ("editorOverviewRuler.border", none),
        ("editorOverviewRuler.errorForeground", status.danger.mark),
        (
            "editorOverviewRuler.warningForeground",
            status.warning.mark,
        ),
        ("editorGutter.addedBackground", status.success.mark),
        ("editorGutter.modifiedBackground", status.warning.mark),
        ("editorGutter.deletedBackground", status.danger.mark),
        ("editorStickyScroll.background", editor),
        ("editorStickyScrollHover.background", p.button_hover),
        ("diffEditor.insertedLineBackground", status.success.fill),
        ("diffEditor.removedLineBackground", status.danger.fill),
        (
            "diffEditor.insertedTextBackground",
            status.success.ink.with_alpha(0.25),
        ),
        (
            "diffEditor.removedTextBackground",
            status.danger.ink.with_alpha(0.25),
        ),
        // What floats over the editor: a card, as Hamlet's menus
        // are.
        ("editorWidget.background", p.card),
        ("editorWidget.foreground", text),
        ("editorWidget.border", p.border),
        ("editorSuggestWidget.background", p.card),
        ("editorSuggestWidget.border", p.border),
        ("editorSuggestWidget.foreground", text),
        ("editorSuggestWidget.selectedBackground", row),
        ("editorSuggestWidget.selectedForeground", text),
        ("editorSuggestWidget.highlightForeground", p.accent),
        ("editorHoverWidget.background", p.card),
        ("editorHoverWidget.border", p.border),
        ("peekView.border", p.accent_fill),
        ("peekViewEditor.background", p.code),
        (
            "peekViewEditor.matchHighlightBackground",
            found.with_alpha(0.3),
        ),
        ("peekViewResult.background", p.card),
        (
            "peekViewResult.matchHighlightBackground",
            found.with_alpha(0.3),
        ),
        ("peekViewResult.selectionBackground", p.selected),
        ("peekViewTitle.background", p.button),
        // The panel around it.
        ("sideBar.background", panel),
        ("sideBar.foreground", text),
        ("sideBar.border", none),
        ("sideBarTitle.foreground", dim),
        ("sideBarSectionHeader.background", panel),
        ("sideBarSectionHeader.foreground", dim),
        ("sideBarSectionHeader.border", none),
        ("list.activeSelectionBackground", p.selected),
        ("list.activeSelectionForeground", text),
        ("list.inactiveSelectionBackground", p.selected),
        ("list.inactiveSelectionForeground", text),
        ("list.hoverBackground", p.button_hover),
        ("list.hoverForeground", text),
        ("list.focusBackground", p.selected),
        ("list.highlightForeground", p.accent),
        ("list.errorForeground", status.danger.ink),
        ("list.warningForeground", status.warning.ink),
        ("tree.indentGuidesStroke", line),
        ("tree.inactiveIndentGuidesStroke", line),
        // Tabs as Hamlet's: the one in front unfilled, lit by its
        // underline.
        ("editorGroup.border", none),
        ("editorGroupHeader.tabsBackground", panel),
        ("editorGroupHeader.tabsBorder", none),
        ("editorGroupHeader.noTabsBackground", panel),
        ("tab.activeBackground", panel),
        ("tab.activeForeground", text),
        ("tab.activeBorder", p.accent_fill),
        ("tab.activeBorderTop", none),
        ("tab.inactiveBackground", panel),
        ("tab.inactiveForeground", dim),
        ("tab.hoverBackground", p.button_hover),
        ("tab.unfocusedHoverBackground", p.button_hover),
        ("tab.border", panel),
        ("tab.unfocusedActiveForeground", dim),
        ("tab.unfocusedActiveBorder", faint),
        ("tab.unfocusedActiveBorderTop", none),
        ("breadcrumb.foreground", dim),
        ("breadcrumb.focusForeground", text),
        ("panel.background", panel),
        ("panel.border", line),
        ("panelTitle.activeForeground", text),
        ("panelTitle.inactiveForeground", dim),
        ("panelTitle.activeBorder", p.accent_fill),
        ("statusBar.background", panel),
        ("statusBar.foreground", dim),
        ("statusBar.border", line),
        ("titleBar.activeBackground", panel),
        ("titleBar.activeForeground", dim),
        ("titleBar.inactiveBackground", panel),
        ("titleBar.inactiveForeground", faint),
        ("titleBar.border", line),
        ("activityBar.background", panel),
        ("activityBar.foreground", p.accent),
        ("activityBar.inactiveForeground", faint),
        ("activityBar.border", line),
        ("activityBar.activeBorder", p.accent_fill),
        ("activityBarBadge.background", p.accent_fill),
        ("activityBarBadge.foreground", on_accent),
        // Fields, as Hamlet's.
        ("input.background", p.input),
        ("input.foreground", text),
        ("input.border", edge),
        ("input.placeholderForeground", hint),
        ("inputOption.activeBorder", p.accent_fill),
        ("inputOption.activeBackground", p.accent_wash),
        ("inputOption.activeForeground", text),
        ("inputValidation.errorBackground", status.danger.fill),
        ("inputValidation.errorBorder", status.danger.mark),
        ("inputValidation.warningBackground", status.warning.fill),
        ("inputValidation.warningBorder", status.warning.mark),
        ("inputValidation.infoBackground", status.info.fill),
        ("inputValidation.infoBorder", status.info.mark),
        ("dropdown.background", p.input),
        ("dropdown.foreground", text),
        ("dropdown.border", edge),
        ("dropdown.listBackground", p.card),
        ("checkbox.background", p.input),
        ("checkbox.foreground", text),
        ("checkbox.border", edge),
        // Buttons: the primary as Hamlet's, a dark accent plate with
        // an accent edge; the rest a framed button.
        ("button.background", p.primary_low),
        ("button.foreground", text),
        ("button.hoverBackground", p.primary_high),
        ("button.border", p.accent_fill),
        ("button.separator", text.with_alpha(0.4)),
        ("button.secondaryBackground", p.button),
        ("button.secondaryForeground", text),
        ("button.secondaryHoverBackground", p.button_hover),
        ("badge.background", p.accent_fill),
        ("badge.foreground", on_accent),
        ("progressBar.background", p.accent_fill),
        ("scrollbar.shadow", none),
        ("scrollbarSlider.background", faint.with_alpha(0.4)),
        ("scrollbarSlider.hoverBackground", faint.with_alpha(0.6)),
        ("scrollbarSlider.activeBackground", faint.with_alpha(0.6)),
        ("menu.background", p.card),
        ("menu.foreground", text),
        ("menu.border", p.border),
        ("menu.selectionBackground", row),
        ("menu.selectionForeground", text),
        ("menu.separatorBackground", line),
        ("quickInput.background", p.card),
        ("quickInput.foreground", text),
        ("quickInputTitle.background", p.card),
        ("quickInputList.focusBackground", row),
        ("quickInputList.focusForeground", text),
        ("pickerGroup.foreground", p.accent),
        ("pickerGroup.border", line),
        ("notifications.background", p.card),
        ("notifications.foreground", text),
        ("notifications.border", p.border),
        ("notificationCenterHeader.background", p.button),
        ("notificationsErrorIcon.foreground", status.danger.mark),
        ("notificationsWarningIcon.foreground", status.warning.mark),
        ("notificationsInfoIcon.foreground", status.info.mark),
        (
            "gitDecoration.modifiedResourceForeground",
            status.warning.ink,
        ),
        (
            "gitDecoration.untrackedResourceForeground",
            status.success.ink,
        ),
        ("gitDecoration.addedResourceForeground", status.success.ink),
        (
            "gitDecoration.deletedResourceForeground",
            status.danger.ink,
        ),
        ("gitDecoration.renamedResourceForeground", status.info.ink),
        (
            "gitDecoration.conflictingResourceForeground",
            status.attention.ink,
        ),
        ("gitDecoration.ignoredResourceForeground", faint),
        (
            "gitDecoration.submoduleResourceForeground",
            status.merged.ink,
        ),
        // The terminal as Hamlet's.
        ("terminal.background", panel),
        ("terminal.foreground", text),
        ("terminalCursor.foreground", p.accent),
        ("terminal.selectionBackground", p.text_selection),
        ("terminal.ansiBlack", terminal.black),
        ("terminal.ansiRed", terminal.red),
        ("terminal.ansiGreen", terminal.green),
        ("terminal.ansiYellow", terminal.yellow),
        ("terminal.ansiBlue", terminal.blue),
        ("terminal.ansiMagenta", terminal.magenta),
        ("terminal.ansiCyan", terminal.cyan),
        ("terminal.ansiWhite", terminal.white),
        ("terminal.ansiBrightBlack", terminal.bright_black),
        ("terminal.ansiBrightRed", terminal.bright_red),
        ("terminal.ansiBrightGreen", terminal.bright_green),
        ("terminal.ansiBrightYellow", terminal.bright_yellow),
        ("terminal.ansiBrightBlue", terminal.bright_blue),
        ("terminal.ansiBrightMagenta", terminal.bright_magenta),
        ("terminal.ansiBrightCyan", terminal.bright_cyan),
        ("terminal.ansiBrightWhite", terminal.bright_white),
    ])
}

/// The colours of code: a hue of the theme for each kind of word.
fn tokens(theme: &HamletTheme) -> Vec<TokenColor> {
    let p = &theme.palette;
    let code = &p.syntax;
    let rule = |scope: &[&str],
                colour: Option<Color>,
                style: &str| {
        TokenColor {
            scope: scope.iter().map(|&s| s.to_owned()).collect(),
            foreground: colour.map(hex),
            font_style: (!style.is_empty()).then(|| style.to_owned()),
        }
    };
    vec![
        rule(
            &["comment", "punctuation.definition.comment"],
            Some(code.comment),
            "italic",
        ),
        rule(
            &[
                "string",
                "punctuation.definition.string",
                "constant.character",
            ],
            Some(code.string),
            "",
        ),
        rule(
            &[
                "constant.numeric",
                "constant.language",
                "constant.character.escape",
                "constant.other",
                "support.constant",
            ],
            Some(code.number),
            "",
        ),
        rule(
            &[
                "keyword",
                "storage",
                "storage.type",
                "storage.modifier",
                "keyword.control",
                "variable.language",
            ],
            Some(code.keyword),
            "",
        ),
        rule(
            &["keyword.operator", "punctuation"],
            Some(p.text_dim),
            "",
        ),
        rule(
            &[
                "entity.name.function",
                "support.function",
                "meta.function-call",
                "support.type.property-name",
                "meta.object-literal.key",
            ],
            Some(code.function),
            "",
        ),
        rule(
            &[
                "entity.name.type",
                "entity.name.class",
                "entity.name.namespace",
                "entity.other.inherited-class",
                "support.type",
                "support.class",
            ],
            Some(code.kind),
            "",
        ),
        rule(
            &[
                "variable",
                "variable.other",
                "variable.parameter",
                "entity.other.attribute-name",
            ],
            Some(p.text),
            "",
        ),
        rule(&["entity.name.tag", "invalid"], Some(code.tag), ""),
        rule(&["markup.deleted"], Some(p.status.danger.ink), ""),
        rule(&["markup.inserted"], Some(p.status.success.ink), ""),
        rule(&["markup.changed"], Some(p.status.warning.ink), ""),
        rule(
            &["markup.heading", "entity.name.section"],
            Some(p.accent),
            "bold",
        ),
        rule(&["markup.bold"], None, "bold"),
        rule(&["markup.italic"], None, "italic"),
        rule(
            &["markup.underline.link", "string.other.link"],
            Some(p.status.info.ink),
            "",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use bevy::window::WindowTheme;
    use hamlet_core::assets::Tuning;
    use hamlet_core::ui::theme::{Measures, Themes};

    use super::*;

    /// Each variant of each shipped theme, by name.
    fn every() -> Vec<(String, WindowTheme, HamletTheme)> {
        let measures = Measures::designed();
        Themes::shipped()
            .iter()
            .flat_map(|theme| {
                theme
                    .variants
                    .iter()
                    .map(|(mode, variant)| {
                        (
                            format!(
                                "{}: {}",
                                theme.name, variant.name
                            ),
                            mode,
                            HamletTheme::new(
                                variant.palette.clone(),
                                &measures,
                            ),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn each_theme_is_dark_or_light_as_its_variant_is() {
        for (name, mode, theme) in every() {
            assert_eq!(
                of(&theme).dark,
                mode == WindowTheme::Dark,
                "{name}"
            );
        }
    }
}
