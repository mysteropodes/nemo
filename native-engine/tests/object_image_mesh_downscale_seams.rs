//! Image-mesh seams in a preview composed below the document size (a 1x screen showing a larger document).
//! Mounted under the binding application tests, which already require history, evaluation and project_media_codec.
use super::fixtures::at;
use super::mesh_command;
use serde_json::json;
/// 1x-screen preview below the document size: a resting mesh composed at 0.5 matches the plain image composed at 0.5
/// within the accepted rest tolerance, so the seam dilation follows the smaller target (half a target pixel) instead
/// of staying half a document pixel, which would let the background show between triangles.
#[test]
fn rest_mesh_seams_stay_closed_in_a_preview_composed_below_the_document_size() {
    use crate::compositor::Compositor;
    use crate::scheduler::OutputScale;
    use super::fixtures::pixel_consumer::{composition, fixture, pixels_at};
    let (mut owner, mesh) = fixture(false);
    let mut gpu = Compositor::new().expect("the pixel criterion requires a real GPU");
    let half = OutputScale::from_factor(0.5).unwrap();
    let plain = pixels_at(
        &mut gpu,
        &composition(&owner.acquire_snapshot(0).unwrap(), 0, true, 1.),
        half,
    );
    assert_eq!(plain.len(), 960 * 540 * 4);
    mesh_command(
        &mut owner,
        "rest-downscaled",
        json!({"command":"object.image.mesh.edit","action":{"kind":"attach","target":at(13),"mesh":mesh}}),
    );
    let snapshot = owner.acquire_snapshot(owner.content_revision()).unwrap();
    let rendered = pixels_at(&mut gpu, &composition(&snapshot, 0, true, 1.), half);
    let differing = plain
        .chunks_exact(4)
        .zip(rendered.chunks_exact(4))
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 1))
        .count();
    assert!(differing <= 13, "downscaled rest seam tolerance: {differing}/518400 pixels");
}
