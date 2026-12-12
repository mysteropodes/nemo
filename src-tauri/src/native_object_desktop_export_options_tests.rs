//! #2375: the export modal's scale and transparent background admitted on the object PNG route; no compositor runs.
use super::*;
use crate::native_object_desktop_export::options::render_output;
use native_engine::scheduler::{OutputScale, OutputSpec};

fn project(width: u32, height: u32) -> OutputSpec {
    OutputSpec::new("frame", "rgba8", width, height, "srgb", "straight").unwrap()
}

#[test]
fn render_output_is_the_project_spec_scaled_by_any_finite_positive_factor() {
    let full_hd = project(1920, 1080);
    assert_eq!(render_output(None, false, true, &full_hd).unwrap(), full_hd);
    assert_eq!(render_output(Some(1.), false, true, &full_hd).unwrap(), full_hd);
    let two = render_output(Some(2.), true, true, &full_hd).unwrap();
    assert_eq!(two.dimensions(), (3840, 2160));
    assert_eq!(two.scale(), OutputScale::from_factor(2.).unwrap());
    assert!(two.transparent_background());
    assert_eq!((two.format(), two.alpha_mode()), ("rgba8", "straight"));
    // The modal's 1.5x, a Custom width (1280 px of 1920) and a render-queue 37 %.
    assert_eq!(render_output(Some(1.5), false, true, &full_hd).unwrap().dimensions(), (2880, 1620));
    assert_eq!(render_output(Some(1280. / 1920.), false, true, &full_hd).unwrap().dimensions(), (1280, 720));
    assert_eq!(render_output(Some(0.37), false, true, &full_hd).unwrap().dimensions(), (710, 400));
    assert_eq!(render_output(Some(0.5), false, true, &project(1921, 1)).unwrap().dimensions(), (961, 1));
    for factor in [0., -0., -2., f64::NAN, f64::INFINITY] {
        let error = render_output(Some(factor), false, true, &full_hd).unwrap_err();
        assert_eq!(error.code, "invalid_request", "{factor}");
    }
    // 3x and 4x of Full HD pass the compositor's 4096 px bound: refused, never cropped or downscaled.
    for factor in [2.14, 3., 4.] {
        let error = render_output(Some(factor), false, true, &full_hd).unwrap_err();
        assert_eq!(error.code, "unavailable");
        assert!(error.message.contains("4096"), "{}", error.message);
    }
    assert_eq!(render_output(Some(4.), false, true, &project(1024, 576)).unwrap().dimensions(), (4096, 2304));
    // SVG, Lottie and Rive have no raster target: the options are refused, the 1x defaults pass.
    assert!(render_output(Some(2.), false, false, &full_hd).is_err());
    assert!(render_output(None, true, false, &full_hd).is_err());
    assert_eq!(render_output(Some(1.), false, false, &full_hd).unwrap(), full_hd);
}

fn project_request(scratch: &Scratch, options: Value) -> (ApplicationMcp, Value) {
    let state = ApplicationMcp::default();
    let request = json!({"apiVersion":2,"requestId":"export-options-new","instanceId":state.instance_id(),
        "newProject":{"canvasW":1280,"canvasH":720,"fps":24.0}});
    let receipt =
        crate::native_object_bootstrap::bootstrap_raw(&state, &request.to_string()).unwrap();
    let receipt = serde_json::to_value(receipt).unwrap();
    let info = state
        .native_project_info(receipt["documentId"].as_str().unwrap())
        .unwrap();
    let mut raw = json!({"apiVersion":2,"requestId":"export-options","instanceId":state.instance_id(),
        "documentId":info["documentId"],"contentRevision":info["contentRevision"],
        "documentSnapshotId":info["documentSnapshotId"],"lifecycleGeneration":info["lifecycleGeneration"],
        "contextId":"scene-root","scopeKind":"authored","frame":0,
        "outputSpec":{"kind":"frame","format":"rgba8","width":1280,"height":720,
            "colorInterpretation":"srgb","alphaMode":"straight"},
        "viewport":{"cssBounds":{"x":0,"y":0,"width":640,"height":360},
            "physicalExtent":{"width":1280,"height":720},"compositionExtent":{"width":1280,"height":720},"reportedDpr":2},
        "destinationDirectory":scratch.destination(),"maximumEncodedBytes":MAX_PNG_BYTES});
    for (key, value) in options.as_object().unwrap() {
        raw[key] = value.clone();
    }
    (state, raw)
}

#[test]
fn a_scaled_transparent_request_keeps_the_1x_owner_proof_and_renders_into_the_scaled_spec() {
    let scratch = Scratch::new();
    let (state, raw) = project_request(&scratch, json!({"scale":3,"transparentBackground":true}));
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| true).unwrap();
    assert_eq!(admitted.output.dimensions(), (1280, 720), "the owner still proves the project extent");
    let seen = Cell::new(None);
    let error = export_with_target(&state, &admitted, scratch.stage(), |consumer| {
        let output = &consumer.output;
        seen.set(Some((output.dimensions(), output.scale(), output.transparent_background())));
        Err(host_error("unavailable", "options-controlled-export-target"))
    })
    .err()
    .unwrap();
    assert_eq!(error.message, "options-controlled-export-target");
    assert_eq!(seen.get(), Some(((3840, 2160), OutputScale::from_factor(3.).unwrap(), true)));
    assert!(!scratch.destination().exists());
}

#[test]
fn off_list_null_oversized_or_non_png_options_refuse_at_admission() {
    for (options, code, reason) in [
        (json!({"scale":0}), "invalid_request", "finite number above 0"),
        (json!({"scale":-1.5}), "invalid_request", "finite number above 0"),
        (json!({"scale":null}), "invalid_request", ""),
        (json!({"scale":"2"}), "invalid_request", ""),
        (json!({"transparentBackground":"yes"}), "invalid_request", ""),
        (json!({"scale":4}), "unavailable", "5120x2880"),
        (json!({"scale":2,"format":"svg"}), "invalid_request", "PNG only"),
        (json!({"transparentBackground":true,"format":"svg"}), "invalid_request", "PNG only"),
    ] {
        let scratch = Scratch::new();
        let (state, raw) = project_request(&scratch, options.clone());
        let error = admit_request(&raw.to_string(), state.instance_id(), |_| true)
            .err()
            .unwrap_or_else(|| panic!("{options} was admitted"));
        assert_eq!(error.code, code, "{options}: {}", error.message);
        assert!(error.message.contains(reason), "{options}: {}", error.message);
        assert!(!scratch.destination().exists());
    }
}
