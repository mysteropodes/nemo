// The desktop preview's scale (#2967 Retina, 1x screens): frames scheduled at the derived scale present 1:1.
// Included into `object_desktop_viewport.rs` `actual_owner`, sharing its owner, port and scheduling fixtures.

/// Retina jaggies: a 2x surface over a 64 px composition derives the 2x preview scale; the frame scheduled at it
/// composes a 128 px target holding the same picture (uniform regions at twice the coordinates; #2375 pins that the
/// scaled scene is redrawn, not upsampled) and the host presents it 1:1. A 1x frame still needs exactly 64 px.
#[test]
fn gpu_supersampled_preview_presents_the_scaled_target_near_one_to_one() {
    let mut gpu = Compositor::new().expect("real headless Metal");
    let snapshot = snapshot("viewport-supersample");
    let input = plan(&snapshot, 7);
    let scale = mapping(128, 64).supersample_scale();
    assert_eq!(scale.factor(), 2.);
    let mut scheduler = FrameScheduler::new();
    let base = schedule(&mut scheduler, &snapshot, 7);
    let live = prepare(&scheduler, &base, &input, &selector(&snapshot, 7)).unwrap();
    let one = gpu.compose_scheduled_object(&live).unwrap();
    let one_px = gpu.readback_scheduled_object_rgba8(&one, &live).unwrap();
    let one_px = one_px.bytes(&live).unwrap().to_vec();
    drop(live);
    scheduler.succeed(base.work_id()).unwrap();
    let work = schedule_scaled(&mut scheduler, &snapshot, 7, scale);
    let live = prepare(&scheduler, &work, &input, &selector(&snapshot, 7)).unwrap();
    let result = gpu.compose_scheduled_object(&live).unwrap();
    let mut host = DesktopViewportHost::new(Port::new(&gpu, &result, &live), mapping(128, 64));
    host.register(result.identity().clone()).unwrap();
    let receipt = host.present_scheduled_object(&gpu, &result, &live).unwrap();
    assert_eq!(receipt.status(), &ViewportStatus::Presented);
    assert_eq!(
        host.test_port().extents,
        vec![(extent(128), extent(128))],
        "1:1 stretch"
    );
    let two = gpu.readback_scheduled_object_rgba8(&result, &live).unwrap();
    assert_eq!(two.dimensions(), (128, 128));
    let two = two.bytes(&live).unwrap();
    let at = |bytes: &[u8], width: usize, x: usize, y: usize| -> [u8; 4] {
        bytes[(y * width + x) * 4..][..4].try_into().unwrap()
    };
    let mut checked = 0;
    for y in 1..63 {
        for x in 1..63 {
            let p = at(&one_px, 64, x, y);
            if (y - 1..=y + 1).any(|v| (x - 1..=x + 1).any(|u| at(&one_px, 64, u, v) != p)) {
                continue;
            }
            for (u, v) in [
                (2 * x, 2 * y),
                (2 * x + 1, 2 * y),
                (2 * x, 2 * y + 1),
                (2 * x + 1, 2 * y + 1),
            ] {
                assert!(
                    at(two, 128, u, v)
                        .iter()
                        .zip(p)
                        .all(|(&a, b)| a.abs_diff(b) <= 1),
                    "({x},{y})"
                );
            }
            checked += 1;
        }
    }
    assert!(checked > 500, "{checked}");
    drop(live);
    scheduler.succeed(work.work_id()).unwrap();
    // The extent check follows each frame's own scheduled scale: a 1x frame needs exactly the composition extent.
    let again = schedule(&mut scheduler, &snapshot, 7);
    let live = prepare(&scheduler, &again, &input, &selector(&snapshot, 7)).unwrap();
    let one = gpu.compose_scheduled_object(&live).unwrap();
    host.test_port_mut().expect(&gpu, &one, &live);
    assert!(matches!(
        host.require_extent(extent(64), one.identity()),
        Ok(())
    ));
    assert!(matches!(
        host.require_extent(extent(128), one.identity()),
        Err(ViewportError::CompositionExtentMismatch { .. })
    ));
    host.register(one.identity().clone()).unwrap();
    assert_eq!(
        host.present_scheduled_object(&gpu, &one, &live)
            .unwrap()
            .status(),
        &ViewportStatus::Presented
    );
    assert_eq!(
        host.test_port().extents.last(),
        Some(&(extent(64), extent(128)))
    );
    drop(live);
    scheduler.succeed(again.work_id()).unwrap();
    assert_eq!(scheduler.lease_counters().live(), 0);
}

/// 1x-screen jaggies: a surface smaller than the composition derives a scale below 1x; the frame scheduled at it
/// composes a target the surface's own size (redrawn with area AA, not shrunk by the display copy) and the host
/// presents it 1:1. Uniform regions keep their colour at half the coordinates.
#[test]
fn gpu_downscaled_preview_presents_the_surface_sized_target_one_to_one() {
    let mut gpu = Compositor::new().expect("real headless Metal");
    let snapshot = snapshot("viewport-downscale");
    let input = plan(&snapshot, 7);
    let scale = mapping(32, 64).supersample_scale();
    assert_eq!(scale.factor(), 0.5);
    let mut scheduler = FrameScheduler::new();
    let base = schedule(&mut scheduler, &snapshot, 7);
    let live = prepare(&scheduler, &base, &input, &selector(&snapshot, 7)).unwrap();
    let one = gpu.compose_scheduled_object(&live).unwrap();
    let one_px = gpu.readback_scheduled_object_rgba8(&one, &live).unwrap();
    let one_px = one_px.bytes(&live).unwrap().to_vec();
    drop(live);
    scheduler.succeed(base.work_id()).unwrap();
    let work = schedule_scaled(&mut scheduler, &snapshot, 7, scale);
    let live = prepare(&scheduler, &work, &input, &selector(&snapshot, 7)).unwrap();
    let result = gpu.compose_scheduled_object(&live).unwrap();
    let mut port = Port::new(&gpu, &result, &live);
    port.mapping = mapping(32, 64);
    let mut host = DesktopViewportHost::new(port, mapping(32, 64));
    host.register(result.identity().clone()).unwrap();
    let receipt = host.present_scheduled_object(&gpu, &result, &live).unwrap();
    assert_eq!(receipt.status(), &ViewportStatus::Presented);
    assert_eq!(host.test_port().extents, vec![(extent(32), extent(32))], "1:1, no shrink");
    let half = gpu.readback_scheduled_object_rgba8(&result, &live).unwrap();
    assert_eq!(half.dimensions(), (32, 32));
    let half = half.bytes(&live).unwrap();
    let at = |bytes: &[u8], width: usize, x: usize, y: usize| -> [u8; 4] {
        bytes[(y * width + x) * 4..][..4].try_into().unwrap()
    };
    let mut checked = 0;
    for y in 1..31 {
        for x in 1..31 {
            // A half-size pixel whose whole 1x footprint (and a ring around it) is one colour keeps that colour.
            let p = at(&one_px, 64, 2 * x, 2 * y);
            if (2 * y - 1..=2 * y + 2).any(|v| (2 * x - 1..=2 * x + 2).any(|u| at(&one_px, 64, u, v) != p)) {
                continue;
            }
            assert!(
                at(half, 32, x, y).iter().zip(p).all(|(&a, b)| a.abs_diff(b) <= 1),
                "({x},{y})"
            );
            checked += 1;
        }
    }
    assert!(checked > 100, "{checked}");
    drop(live);
    scheduler.succeed(work.work_id()).unwrap();
    assert_eq!(scheduler.lease_counters().live(), 0);
}
