//! The raster branch of the existing object compositor, preserving pinned paint order and cache ownership.
use crate::compositor::object_compositor::prepare_command;
use crate::compositor::{Compositor, CompositorError};
use crate::object_render_scene::object_scene_style_emit::PreparedItem;
use crate::object_render_scene::viewport_checker::review::{draw_review_outlines, outline_of};
use crate::object_render_scene::viewport_checker::review_ghost::is_review_ghost;
use crate::object_render_scene::viewport_checker::shadow::is_shadow_guide;
use crate::object_render_scene::{
    folder_ranks, ordered_entries, ordered_entries_ranked, ObjectCompositionWitness, PaintEntry,
};
use vello::kurbo::Affine;
impl Compositor {
    #[cfg(all(feature = "application", feature = "project_media_codec"))]
    pub(super) fn retire_raster_cache(
        &mut self,
        prepared: &ObjectCompositionWitness,
        dimensions: (u32, u32),
    ) -> Result<(), CompositorError> {
        if self.retained_object_reference.as_ref().is_some_and(|old| {
            old.has_raster_images() && !old.reference_matches_plan(prepared.plan())
        }) {
            self.retire_object_reference_for(prepared.plan(), dimensions)?;
        }
        Ok(())
    }
    /// Ghost images the live frame does not draw would stay resident (and charged) in the renderer's atlas for as long
    /// as it lives: start a fresh one rather than accumulating a decoded image per ghost frame. A ghost set already
    /// resident (pan, zoom and repeat presents draw the same memoised images) costs no reset and no re-upload.
    #[cfg(all(feature = "application", feature = "project_media_codec"))]
    pub(super) fn release_ghost_images(
        &mut self,
        prepared: &ObjectCompositionWitness,
    ) -> Result<(), CompositorError> {
        let Some(ghosts) = prepared.ghost_underlay() else {
            return Ok(());
        };
        let drawn = ghosts.foreign_image_ids(prepared);
        if drawn.iter().all(|id| self.resident_ghost_images.contains(id)) {
            return Ok(());
        }
        self.reset_object_image_cache()?;
        self.ghost_cache_resets += 1;
        self.resident_ghost_images = drawn;
        Ok(())
    }
    /// Times a ghost image set forced the object image cache to be rebuilt (a probe for "unchanged set, no reset").
    #[cfg(all(test, feature = "application", feature = "project_media_codec"))]
    pub(crate) fn ghost_cache_resets(&self) -> u64 {
        self.ghost_cache_resets
    }
    /// Restore every live native image before a Vello render that draws them: a solid-only resolve replaces the image atlas
    /// with a 1x1 texture while retaining residency, and the layered path renders many scenes per frame.
    #[cfg(all(feature = "application", feature = "project_media_codec"))]
    pub(super) fn restore_object_images(&mut self, prepared: &ObjectCompositionWitness) {
        if prepared.has_scene_images() {
            self.retained_object_reference = Some(prepared.without_media());
        }
        // Vello can replace an image atlas on a solid-only pass. Every live native asset is
        // explicitly restored before use; instances of the same asset share one ImageData ID.
        for image in prepared.raster_images().chain(prepared.brush_images()) {
            self.renderer.mark_override_image_dirty(image);
        }
        // #2358 GHOST-UNDER: the ghost frames' images are restored like any live native asset.
        for image in prepared.ghost_underlay().into_iter().flat_map(|g| g.images()) {
            self.renderer.mark_override_image_dirty(image);
        }
    }
    /// `downscale`: the output scale when below 1 (a preview composed under the document size), else 1.
    pub(super) fn emit_object_paint_sequence(
        &mut self,
        prepared: &ObjectCompositionWitness,
        downscale: f64,
    ) -> Result<(), CompositorError> {
        #[cfg(all(feature = "application", feature = "project_media_codec"))]
        self.restore_object_images(prepared);
        // Append the whole artwork after all per-item paint, preserving stroke,
        // gradient, glyph and image transforms. No affine is applied twice.
        let camera = prepared.camera_matrix();
        let clip = if camera.is_some() {
            Some(
                prepared
                    .camera_clip_dimensions()
                    .ok_or_else(|| CompositorError::new("stored camera clip is unavailable"))?,
            )
        } else {
            None
        };
        let mut artwork = vello::Scene::new();
        let scene = if camera.is_some() {
            &mut artwork
        } else {
            &mut self.scene
        };
        // Onion / Ghost All sit UNDER the live frame (baseline stack order): drawn first, in the same artwork scene,
        // so the camera / viewport navigation applies to them exactly once and live pixels win where they overlap.
        #[cfg(all(feature = "application", feature = "project_media_codec"))]
        if let Some(ghosts) = prepared.ghost_underlay() {
            ghosts.draw(scene);
        }
        // #2372: the viewport-only Current frame outline (an export witness has none): vector items, not text, video or images.
        let outline = prepared.viewport_outline();
        // #2373: the viewport-only hidden Shadow guides (an export witness hides none).
        let hide_shadow = prepared.viewport_hides_shadow_guides();
        let skip_ghosts = prepared.skips_review_ghosts();
        // #2371: the viewport-only Review view leaves out what it hides and dashes the corrections over the artwork.
        let review = prepared.viewport_review();
        let mut outlines = Vec::new();
        // A folder's children paint at the folder's own place in the stack (see `folder_ranks`).
        let ranks = folder_ranks(prepared.plan().packet());
        let entries: Vec<PaintEntry<'_>> = match &ranks {
            Some(ranks) => ordered_entries_ranked(prepared.plan(), &|layer| {
                ranks.get(&layer).copied().unwrap_or((usize::MAX, 0))
            }),
            None => ordered_entries(prepared.plan()).collect(),
        };
        for entry in entries {
            if hide_shadow && is_shadow_guide(&entry) {
                continue;
            }
            // #2371: an export leaves the review ghosts out; the viewport draws them.
            if skip_ghosts && is_review_ghost(&entry) {
                continue;
            }
            if let Some(review) = review {
                if review.hides(&entry) {
                    continue;
                }
                outlines.extend(outline_of(review, &entry));
            }
            emit_entry(prepared, entry, scene, outline, downscale)?;
        }
        draw_review_outlines(&outlines, scene);
        if let Some(matrix) = camera {
            let (width, height) = clip.expect("camera clip preflighted");
            self.scene.push_clip_layer(
                vello::peniko::Fill::NonZero,
                Affine::IDENTITY,
                &vello::kurbo::Rect::new(0., 0., f64::from(width), f64::from(height)),
            );
            self.scene.append(&artwork, Some(Affine::new(matrix)));
            self.scene.pop_layer();
        }
        Ok(())
    }
}

/// One paint entry drawn into `scene` exactly as the flat sequence draws it (shared with the layered path, which draws one
/// layer's entries at a time), so a family renders the same whichever compositor entry reaches it.
pub(super) fn emit_entry(
    prepared: &ObjectCompositionWitness,
    entry: PaintEntry<'_>,
    scene: &mut vello::Scene,
    outline: Option<f64>,
    downscale: f64,
) -> Result<(), CompositorError> {
    let _ = downscale; // read only by the media-codec raster arm
    match entry {
        PaintEntry::Contour(command) => {
            paint_item(&prepare_command(command)?, scene, command.path(), outline)
        }
        PaintEntry::Text(source) => source.draw(scene),
        PaintEntry::Component(source) => {
            paint_item(&source.prepared, scene, &source.path, outline)
        }
        // T12: a video slot draws only from its decoded frame, never blank.
        PaintEntry::Video(index) => {
            let (image, transform, opacity) = prepared
                .video_image(index)
                .ok_or_else(|| CompositorError::new("native video frame is unavailable"))?;
            paint_image(scene, image, transform, opacity);
        }
        PaintEntry::Duplicator(source) => {
            paint_item(&source.prepared, scene, &source.path, outline)
        }
        PaintEntry::Dab(dab) => dab.prepared.draw(scene, Affine::IDENTITY, &dab.path),
        #[cfg(all(feature = "application", feature = "project_media_codec"))]
        PaintEntry::Brush(index) => {
            if let Some((image, transform, opacity)) = prepared
                .brush_image(index)
                .map_err(|_| CompositorError::new("admitted brush image unavailable"))?
            {
                paint_image(scene, image, transform, opacity);
            }
        }
        PaintEntry::Raster(index) => {
            #[cfg(all(feature = "application", feature = "project_media_codec"))]
            {
                if !prepared
                    .replay_raster_mesh(index, scene, downscale)
                    .map_err(CompositorError::new)?
                {
                    let (image, transform, opacity) =
                        prepared.raster_image(index).ok_or_else(|| {
                            CompositorError::new("native raster resource is unavailable")
                        })?;
                    paint_image(scene, image, transform, opacity);
                }
            }
            #[cfg(not(all(feature = "application", feature = "project_media_codec")))]
            {
                let _ = index;
                return Err(CompositorError::new(
                    "native raster resources require project media support",
                ));
            }
        }
    }
    Ok(())
}

/// One image at its placement. An image scaled to 0 covers nothing: its placement has no inverse to sample through.
pub(super) fn paint_image(
    scene: &mut vello::Scene,
    image: &vello::peniko::ImageData,
    transform: Affine,
    opacity: f32,
) {
    if transform.determinant() != 0. {
        let brush = vello::peniko::ImageBrush::new(image.clone()).multiply_alpha(opacity);
        scene.draw_image(&brush, transform);
    }
}

/// One vector item: as authored, or as the baseline outline when the viewport asked for it.
fn paint_item(
    item: &PreparedItem,
    scene: &mut vello::Scene,
    path: &vello::kurbo::BezPath,
    outline: Option<f64>,
) {
    match outline {
        Some(width) => item.draw_outline(scene, Affine::IDENTITY, path, width),
        None => item.draw(scene, Affine::IDENTITY, path),
    }
}

#[cfg(all(feature = "application", feature = "project_media_codec"))]
impl Compositor {
    /// Existing renderer/device/cache authority. Construct first: failure retains
    /// the previous renderer, scene, witness and charged immutable resources.
    pub(super) fn reset_object_image_cache(&mut self) -> Result<(), CompositorError> {
        let renderer = vello::Renderer::new(
            &self.device,
            vello::RendererOptions {
                antialiasing_support: vello::AaSupport::area_only(),
                use_cpu: true,
                ..Default::default()
            },
        )
        .map_err(|error| CompositorError::new(format!("reset Vello image cache: {error}")))?;
        self.renderer = renderer;
        self.scene.reset();
        self.retained_object_reference = None;
        self.last_reference_image = None;
        self.resident_ghost_images.clear();
        Ok(())
    }
    /// Called only on an admitted brush cache miss, before charged replacement
    /// decode/bake. An absent retained brush witness proves no brush mirrors:
    /// every normal image draw retains its complete witness until this reset.
    pub fn retire_object_brush_resources(
        &mut self,
        ids: &[String],
        dimensions: (u32, u32),
    ) -> Result<(), CompositorError> {
        crate::compositor::object_compositor::output_budget(
            dimensions.0,
            dimensions.1,
            self.device.limits().max_texture_dimension_2d,
        )?;
        if ids.is_empty() || ids.iter().any(|id| id.is_empty()) {
            return Err(CompositorError::new(
                "brush retirement requires actual resource identities",
            ));
        }
        if self
            .retained_object_reference
            .as_ref()
            .is_some_and(|old| old.plan().has_brushes())
        {
            self.reset_object_image_cache()?;
        }
        Ok(())
    }
}
