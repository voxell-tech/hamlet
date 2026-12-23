//! Text inputs that are laid out again only when they change.

use bevy::app::{App, PostUpdate, Startup};
use bevy::ecs::change_detection::{
    DetectChanges, DetectChangesMut, Ref, Tick,
};
use bevy::ecs::entity::{Entity, EntityHashMap};
use bevy::ecs::lifecycle::RemovedComponents;
use bevy::ecs::query::{Added, Changed, Or, With};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::common_conditions::resource_changed;
use bevy::ecs::schedule::{
    IntoScheduleConfigs, ScheduleCleanupPolicy, SystemCondition,
};
use bevy::ecs::system::{Local, Query};
use bevy::ecs::world::World;
use bevy::math::Rect;
use bevy::text::{
    EditableText, EditableTextGeneration, EditableTextSystems,
    FontHinting, LineHeight, RemSize, TextFont, TextLayoutInfo,
};
use bevy::ui::widget::{
    update_editable_text_content_size, update_editable_text_layout,
    update_editable_text_styles,
};
use bevy::ui::{ComputedUiRenderTargetInfo, UiSystems};

pub fn plugin(app: &mut App) {
    app.init_resource::<Resized>()
        .add_systems(Startup, steady)
        .add_systems(
            PostUpdate,
            rest_carets.after(update_editable_text_layout),
        );
}

/// A field's caret, whether it shows and where, and when the field's
/// words or its caret last changed.
struct Caret {
    drawn: Option<(bool, Rect)>,
    changed: Tick,
}

/// Bevy writes every field's caret each frame, so every field looks
/// changed and is drawn up again. Here one whose caret was written as
/// it was is taken back to when it last changed.
fn rest_carets(
    mut fields: Query<
        (
            Entity,
            &mut TextLayoutInfo,
            Ref<EditableTextGeneration>,
            Ref<FontHinting>,
        ),
        With<EditableText>,
    >,
    mut carets: Local<EntityHashMap<Caret>>,
    mut gone: RemovedComponents<EditableText>,
) {
    for field in gone.read() {
        carets.remove(&field);
    }
    for (field, mut info, words, hinting) in &mut fields {
        let drawn = info.cursor;
        match carets.get(&field) {
            Some(caret)
                if caret.drawn == drawn
                    && !words.is_changed()
                    && !hinting.is_changed() =>
            {
                info.set_last_changed(caret.changed);
            }
            _ => {
                let changed = info.last_changed();
                carets.insert(field, Caret { drawn, changed });
            }
        }
    }
}

/// Marked changed when a system sets the size a field requests.
/// `EditableText` cannot say so, because Bevy reads it mutably each
/// frame and it is always changed.
#[derive(Resource, Default)]
pub struct Resized;

/// Bevy reads every `EditableText` mutably each frame, so its size
/// system sees all of them changed and sets their sizes again, and
/// the layout of everything above them is done again. Here that
/// system runs only when something it reads has changed.
fn steady(world: &mut World) {
    world.schedule_scope(PostUpdate, |world, schedule| {
        let removed = schedule.remove_systems_in_set(
            update_editable_text_content_size,
            world,
            ScheduleCleanupPolicy::RemoveSystemsOnly,
        );
        // Without Bevy's own panels the system is not there.
        if removed.is_ok_and(|removed| removed > 0) {
            schedule.add_systems(
                update_editable_text_content_size
                    .run_if(
                        sized
                            .or_eager(resource_changed::<RemSize>)
                            .or_eager(resource_changed::<Resized>),
                    )
                    .in_set(UiSystems::Content)
                    .before(update_editable_text_styles)
                    .before(EditableTextSystems),
            );
        }
    });
}

fn sized(
    fields: Query<
        (),
        Or<(
            Added<EditableText>,
            Changed<TextFont>,
            Changed<LineHeight>,
            Changed<ComputedUiRenderTargetInfo>,
        )>,
    >,
) -> bool {
    !fields.is_empty()
}
