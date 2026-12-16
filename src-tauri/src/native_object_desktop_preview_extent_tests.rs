//! Object extent and owned-project correspondence; controlled targets only.
use crate::native_object_desktop_preview::tests::*;

// Scalar New is the actual project authority; no fabricated metadata/owner.
fn extent_project(
    width: u32,
    height: u32,
) -> (crate::application_mcp::ApplicationMcp, serde_json::Value) {
    let state = crate::application_mcp::ApplicationMcp::default();
    let new = json!({"apiVersion":2,"requestId":"extent-new","instanceId":state.instance_id(),
        "newProject":{"canvasW":width,"canvasH":height,"fps":24.0}});
    let receipt = crate::native_object_bootstrap::bootstrap_raw(&state, &new.to_string()).unwrap();
    let receipt = serde_json::to_value(receipt).unwrap();
    let info = state
        .native_project_info(receipt["documentId"].as_str().unwrap())
        .unwrap();
    let raw = json!({"apiVersion":2,"requestId":"extent-preview","instanceId":state.instance_id(),
        "documentId":info["documentId"],"contentRevision":info["contentRevision"],
        "documentSnapshotId":info["documentSnapshotId"],"lifecycleGeneration":info["lifecycleGeneration"],
        "contextId":"scene-root","scopeKind":"authored","frame":0,
        "outputSpec":{"kind":"frame","format":"rgba8","width":width,"height":height,"colorInterpretation":"srgb","alphaMode":"straight"},
        "viewport":{"cssBounds":{"x":0,"y":0,"width":640,"height":360},
            "physicalExtent":{"width":1280,"height":720},"compositionExtent":{"width":width,"height":height},"reportedDpr":2}});
    (state, raw)
}

#[test]
fn object_extent_bounds_preserve_the_fixed_opacity_contract_without_gpu() {
    use crate::native_application_contract::{OutputSpecInput, ViewportInput};
    for (width, height) in [(1, 1), (320, 180), (1920, 1080), (4096, 4096)] {
        let (_, raw) = extent_project(width, height);
        let output: OutputSpecInput = serde_json::from_value(raw["outputSpec"].clone()).unwrap();
        let admitted = output.admit_object().unwrap();
        assert_eq!(admitted.dimensions(), (width, height));
        let viewport: ViewportInput = serde_json::from_value(raw["viewport"].clone()).unwrap();
        assert_eq!(
            viewport
                .admit_object(&admitted)
                .unwrap()
                .composition_extent()
                .width,
            width
        );
        assert_eq!(output.admit().is_ok(), (width, height) == (320, 180));
        assert_eq!(viewport.admit().is_ok(), (width, height) == (320, 180));
    }
    let f = Fixture::new();
    for (width, height) in [
        (0, 180),
        (320, 0),
        (4097, 1),
        (1, 4097),
        (u32::MAX, u32::MAX),
    ] {
        let mut raw = f.raw.clone();
        raw["outputSpec"]["width"] = json!(width);
        raw["outputSpec"]["height"] = json!(height);
        raw["viewport"]["compositionExtent"] = json!({"width":width,"height":height});
        assert_eq!(
            admit_request(&raw.to_string(), f.state.instance_id())
                .err()
                .unwrap()
                .code,
            "invalid_request"
        );
    }
    for (field, value) in [
        ("kind", "image"),
        ("format", "rgba16f"),
        ("colorInterpretation", "linear"),
        ("alphaMode", "premultiplied"),
    ] {
        let mut raw = f.raw.clone();
        raw["outputSpec"][field] = json!(value);
        assert_eq!(
            admit_request(&raw.to_string(), f.state.instance_id())
                .err()
                .unwrap()
                .code,
            "invalid_request"
        );
    }
    let mut mismatch = f.raw.clone();
    mismatch["viewport"]["compositionExtent"] = json!({"width":1920,"height":1080});
    assert_eq!(
        admit_request(&mismatch.to_string(), f.state.instance_id())
            .err()
            .unwrap()
            .code,
        "invalid_request"
    );
    assert_eq!(f.creations.get(), 0);
    assert_eq!(f.trace.borrow().acquisitions, 0);
}

#[test]
fn ordinary_default_new_reaches_preview_target_with_its_owned_canvas_without_gpu() {
    let (state, raw) = extent_project(1920, 1080);
    let document = raw["documentId"].as_str().unwrap();
    let before = state.native_project_info(document).unwrap();
    assert_eq!(
        (before["canvasW"].as_u64(), before["canvasH"].as_u64()),
        (Some(1920), Some(1080))
    );
    assert_eq!(before["fps"], json!(24.0));
    let request = admit_request(&raw.to_string(), state.instance_id()).unwrap();
    let called = std::cell::Cell::new(0);
    let error = crate::native_object_desktop_preview::preview_with_target(&state, &request, |_| {
        called.set(called.get() + 1);
        Err(host_error("unavailable", "extent-controlled-target"))
    })
    .err()
    .unwrap();
    assert_eq!(error.message, "extent-controlled-target");
    assert_eq!(called.get(), 1);
    assert_eq!(state.native_project_info(document).unwrap(), before);
}

#[test]
fn preview_project_size_and_bare_drawing_compatibility_refuse_before_target() {
    for (width, height, output_width, output_height) in [
        // A target smaller than the canvas on either axis; a larger one frames it (see the test below).
        (64, 48, 63, 48),
        (320, 180, 1920, 179),
        (1920, 1080, 320, 180),
    ] {
        let (state, mut raw) = extent_project(width, height);
        let document = raw["documentId"].as_str().unwrap().to_owned();
        let before = state.native_project_info(&document).unwrap();
        raw["outputSpec"]["width"] = json!(output_width);
        raw["outputSpec"]["height"] = json!(output_height);
        raw["viewport"]["compositionExtent"] = json!({"width":output_width,"height":output_height});
        let request = admit_request(&raw.to_string(), state.instance_id()).unwrap();
        let called = std::cell::Cell::new(0);
        assert!(crate::native_object_desktop_preview::preview_with_target(
            &state,
            &request,
            |_| {
                called.set(called.get() + 1);
                Err(host_error("internal", "mismatched project reached target"))
            }
        )
        .is_err());
        assert_eq!(called.get(), 0);
        assert_eq!(state.native_project_info(&document).unwrap(), before);
    }
    let f = Fixture::new();
    let mut raw = f.raw.clone();
    raw["outputSpec"]["width"] = json!(1920);
    raw["outputSpec"]["height"] = json!(1080);
    raw["viewport"]["compositionExtent"] = json!({"width":1920,"height":1080});
    let request = admit_request(&raw.to_string(), f.state.instance_id()).unwrap();
    assert!(crate::native_object_desktop_preview::preview_with_target(
        &f.state,
        &request,
        |_| panic!("bare drawing admits only the original 320x180 output")
    )
    .is_err());
    assert_eq!(f.creations.get(), 0);
    assert_eq!(f.trace.borrow().acquisitions, 0);
}

/// The baseline canvas fills the whole canvas area: a preview target larger than the project canvas frames it, with the
/// pasteboard around, so it reaches the target (exports keep `require_project_output`'s exact extent).
#[test]
fn preview_target_larger_than_the_canvas_frames_it_and_reaches_the_target_without_gpu() {
    let (state, mut raw) = extent_project(320, 180);
    let document = raw["documentId"].as_str().unwrap().to_owned();
    let before = state.native_project_info(&document).unwrap();
    raw["outputSpec"]["width"] = json!(400);
    raw["outputSpec"]["height"] = json!(240);
    raw["viewport"]["compositionExtent"] = json!({"width":400,"height":240});
    let request = admit_request(&raw.to_string(), state.instance_id()).unwrap();
    let called = std::cell::Cell::new(0);
    let error = crate::native_object_desktop_preview::preview_with_target(&state, &request, |_| {
        called.set(called.get() + 1);
        Err(host_error("unavailable", "framed-controlled-target"))
    })
    .err()
    .unwrap();
    assert_eq!(error.message, "framed-controlled-target");
    assert_eq!(called.get(), 1);
    assert_eq!(state.native_project_info(&document).unwrap(), before);
}

#[path = "native_object_desktop_preview_camera_return_tests.rs"]
mod camera_return_tests;

// The object path enters the occlusion diagnostics' preview scope per request, closed with the
// receipt's status (before this, every object acquisition recorded preview=null).
#[cfg(target_os = "macos")]
#[test]
fn gpu_object_preview_correlates_occlusion_diagnostics_per_request() {
    let diagnostics = crate::native_application_viewport::test_observations();
    let f = Fixture::new();
    f.trace.borrow_mut().mode = 1;
    assert_eq!(f.run(&f.raw.to_string()).unwrap().status, "deferred-timeout");
    diagnostics.validate_last("deferred-timeout");
    f.trace.borrow_mut().mode = 0;
    assert_eq!(f.run(&f.raw.to_string()).unwrap().status, "presented");
    diagnostics.validate_last("presented");
}

/// Retina jaggies: a 2x surface (CSS 320x180 at DPR 2) over the 320x180 document composes the preview at 640x360 and
/// hands that to the surface for a ~1:1 stretch; the same pixels sit at twice the coordinates. The request, the
/// composition extent and the receipt stay in document units.
#[test]
fn gpu_retina_viewport_presents_the_supersampled_preview() {
    fn dense(source: &SurfacePresentation<'_>) {
        assert_eq!((source.texture.width(), source.texture.height()), (640, 360));
        let row = 640 * 4;
        let buffer = source.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("object-desktop-retina-pixel"),
            size: (row * 360) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = source.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: source.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(360) },
            },
            wgpu::Extent3d { width: 640, height: 360, depth_or_array_layers: 1 },
        );
        source.queue.submit(Some(encoder.finish()));
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |value| tx.send(value).unwrap());
        source.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
        let bytes = slice.get_mapped_range();
        let at = |x: usize, y: usize| &bytes[y * row as usize + x * 4..][..4];
        // The 1x checks at (8,8) and (40,40), at twice the coordinates.
        assert_eq!(at(17, 17), &[0, 0, 255, 255]);
        assert_eq!(at(81, 81), &[255; 4]);
        drop(bytes);
        buffer.unmap();
    }
    let f = Fixture::new();
    let mut raw = f.raw.clone();
    raw["viewport"]["physicalExtent"] = json!({"width":640,"height":360});
    raw["viewport"]["reportedDpr"] = json!(2);
    f.trace.borrow_mut().source_width = Some(640);
    f.trace.borrow_mut().pixel_check = Some(dense);
    let receipt = f.run(&raw.to_string()).unwrap();
    assert_eq!(receipt.status, "presented");
    assert_eq!(f.trace.borrow().acquisitions, 1);
    // The 1x surface of the same document still composes at the document size.
    f.trace.borrow_mut().source_width = None;
    f.trace.borrow_mut().pixel_check = None;
    assert_eq!(f.run(&f.raw.to_string()).unwrap().status, "presented");
    assert_eq!(f.trace.borrow().acquisitions, 2);
    f.release();
}
