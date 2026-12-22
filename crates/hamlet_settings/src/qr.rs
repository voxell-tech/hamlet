//! The QR code of a pairing link, drawn as one image.

use bevy::asset::{Assets, RenderAssetUsages};
use bevy::color::Color;
use bevy::image::{Image, ImageSampler};
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat,
};
use bevy::ui::widget::{ImageNode, NodeImageMode};
use bevy::ui::{BackgroundColor, Node, px};
use hamlet_core::ui::{AnyView, Cx};
use qrcodegen::{QrCode, QrCodeEcc};

/// The pixels each module is drawn with, and the modules of quiet
/// space around the code, which a reader needs.
const MODULE: u32 = 6;
const QUIET: i32 = 2;

/// The pixels of `text` as a QR code, dark on white, with its side in
/// pixels, or nothing when `text` is too long for one.
pub(crate) fn pixels(text: &str) -> Option<(Vec<u8>, u32)> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let modules = code.size() + 2 * QUIET;
    let side = modules as u32 * MODULE;
    let mut data = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let (mx, my) = (
                (x / MODULE) as i32 - QUIET,
                (y / MODULE) as i32 - QUIET,
            );
            let dark = code.get_module(mx, my);
            let value = if dark { 0 } else { 255 };
            data.extend([value, value, value, 255]);
        }
    }
    Some((data, side))
}

/// The code of `text`, `side` logical pixels wide, or nothing.
pub(crate) fn view(text: String, side: f32) -> AnyView {
    AnyView::new(move |cx: &mut Cx| {
        let Some((data, size)) = pixels(&text) else {
            return cx.build(hamlet_core::ui::styles::bare());
        };
        let mut image = Image::new(
            Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        // Sharp squares, however it is scaled.
        image.sampler = ImageSampler::nearest();
        // A window without images, as a test has, draws no code.
        let Some(mut images) =
            cx.world.get_resource_mut::<Assets<Image>>()
        else {
            return cx.build(hamlet_core::ui::styles::bare());
        };
        let handle = images.add(image);
        // A node of its own, so no view's paint tints the image.
        cx.world
            .spawn((
                Node {
                    width: px(side),
                    height: px(side),
                    ..Node::default()
                },
                BackgroundColor(Color::WHITE),
                ImageNode::new(handle)
                    .with_mode(NodeImageMode::Stretch),
            ))
            .id()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_drawn_dark_on_white_with_a_quiet_edge() {
        let link = "hamlet://pair?a=wss%3A%2F%2F10.0.0.2%3A7314&k=x&\
                    c=K7M2QX9A";
        let (data, side) = pixels(link).unwrap();
        assert_eq!(data.len() as u32, side * side * 4);
        // The corner is quiet space, white.
        assert_eq!(&data[..4], &[255, 255, 255, 255]);
        // The finder pattern's corner is dark.
        let at = ((QUIET as u32 * MODULE) * side
            + QUIET as u32 * MODULE)
            * 4;
        assert_eq!(&data[at as usize..at as usize + 3], &[0, 0, 0]);
        assert!(pixels(&"x".repeat(5000)).is_none());
    }
}
