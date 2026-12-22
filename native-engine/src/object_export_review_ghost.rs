//! #2371: a team-review ghost (`vectorExt.review.isRevisionGhost`) is the frozen "before" copy a reviewer looks at, never
//! artwork. Baseline origin/main leaves it out of every output and keeps it on screen: export.js:72 filters
//! `!sd.isRevisionGhost` from the strokes of every exported frame (PNG, video, SVG), export.js:1122 does the same for the
//! Lottie/Rive frames, and the raster readback builds its scene with `excludeGhosts` (engine-bridge.js:4466), while the live
//! canvas keeps drawing it. So the rule belongs to the witness and the export walkers, never to the shared frame read.
use crate::object_frame_packet::ObjectRecord;
use crate::object_render_scene::render_vector_path::paints_nothing;
use crate::object_render_scene::{
    ordered_entries, ObjectCompositionWitness, ObjectPaintPlan, PaintEntry,
};

impl ObjectCompositionWitness {
    /// Whether this witness leaves the review ghosts out: every export does, the viewport never does.
    pub(crate) fn skips_review_ghosts(&self) -> bool {
        !self.viewport
    }
}

/// A vector item (plain, component-inner or duplicator copy) whose record is a review ghost.
pub(crate) fn is_review_ghost(entry: &PaintEntry<'_>) -> bool {
    match entry {
        PaintEntry::Contour(command) => command.source().record().is_revision_ghost(),
        PaintEntry::Component(paint) => paint.record.is_revision_ghost(),
        PaintEntry::Duplicator(paint) => paint.record.is_revision_ghost(),
        _ => false,
    }
}

/// A shape its layer or a parent scaled to 0: the scene keeps its place, a file has nothing to write for it.
fn paints_no_ink(entry: &PaintEntry<'_>) -> bool {
    let stroked = |record: &ObjectRecord| record.vector().is_some_and(|body| body.has_real_stroke);
    match entry {
        PaintEntry::Contour(command) => paints_nothing(command.path(), stroked(command.source().record())),
        PaintEntry::Component(paint) => paints_nothing(&paint.path, stroked(&paint.record)),
        PaintEntry::Duplicator(copy) => paints_nothing(&copy.path, stroked(&copy.record)),
        PaintEntry::Dab(dab) => paints_nothing(&dab.path, dab.svg_rgba.is_none()),
        _ => false,
    }
}

/// The paint entries a file export (SVG, Lottie, Rive) writes: the plan's paint order without the review ghosts and the shapes
/// that have no size.
pub(crate) fn exported_entries<'p>(
    plan: &'p ObjectPaintPlan,
) -> impl Iterator<Item = PaintEntry<'p>> + 'p {
    ordered_entries(plan).filter(|entry| !is_review_ghost(entry) && !paints_no_ink(entry))
}
