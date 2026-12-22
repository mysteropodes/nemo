//! The parent matrix inside an entered component. The baseline swaps the component's layers in for the scene's (`enterSymbol`), so
//! `buildSceneJson` multiplies a layer's opacity by its ancestors' (`op *= mat.op`, `imgOp *= mat.op`); the placed instance gives
//! each inner layer its own Motion only (`getEffectiveStrokes`). A component stores layer opacity and no other Motion.
use super::fixture::{Doc, Drawn};
use super::{assert_points, brushed, draws};
use crate::history::NativeObjectHistory;
use crate::object_codec::decode_storage_project;
use crate::object_frame_packet::solo_view;
use serde_json::{json, Value};

const CHILDREN: [&str; 9] =
    ["vector", "vector+vector", "mask+vector", "dabbed", "image", "text", "vector+image", "vector+text", "image+text"];
const PARENTS: [&str; 14] = [
    "vector", "mask", "mask+vector", "dabbed", "image", "text", "vector+image", "vector+text", "image+text", "empty", "null", "folder",
    "guide", "effect",
];

/// The layers of `doc` as the layers of component "comp", which the scene's only layer places.
fn inside(doc: &Doc) -> Value {
    fn renamed(value: &Value) -> Value {
        match value {
            Value::Object(map) => map
                .iter()
                .map(|(k, v)| (k.clone(), if k == "contextId" && v == "scene-root" { json!("comp") } else { renamed(v) }))
                .collect(),
            Value::Array(items) => items.iter().map(renamed).collect(),
            other => other.clone(),
        }
    }
    let scene = Doc::of(&[("host", "empty", None)]).json();
    let mut out = doc.json();
    let mut inner = renamed(&json!({"objects":out["objects"],"items":out["items"],"holders":out["propertyHolders"],
        "context":out["compositionOrder"]["contexts"][0]}));
    out["componentTables"] = json!({"components":{"format":"nemo.native-component-set","formatVersion":1,
        "components":[{"symbolId":"comp","totalFrames":8,"layers":out["layers"],"objects":inner["objects"]}],
        "instances":[{"contextId":"scene-root","layerUid":"host","symbolId":"comp","symPlayMode":"loop"}]}});
    out["compositionOrder"]["contexts"] = json!([scene["compositionOrder"]["contexts"][0], inner["context"].take()]);
    out["layers"] = scene["layers"].clone();
    out["objects"] = json!([]);
    for (key, from) in [("items", "items"), ("propertyHolders", "holders")] {
        if !inner[from].is_null() {
            out[key] = inner[from].take();
        }
    }
    out
}
fn owner(doc: &Doc) -> NativeObjectHistory {
    let project = decode_storage_project(inside(doc).to_string().as_bytes()).unwrap_or_else(|e| panic!("decode {e:?}"));
    NativeObjectHistory::new("component-parents", project).unwrap()
}
fn faded(spec: &[(&str, &str, Option<&str>)], opacity: &[(&str, f64)]) -> Doc {
    let mut doc = Doc::of(spec);
    for (uid, value) in opacity {
        doc.holders.push(json!({"target":{"contextId":"scene-root","layerUid":uid},"properties":[{"property":"opacity","static":[value]}]}));
    }
    doc
}
/// The opacity each drawn thing of `layer` is painted with: contours, images, then glyphs (an 8-bit alpha).
fn opacities(drawn: &Drawn, layer: usize) -> Vec<f64> {
    let scene = &drawn.scene;
    let mut out: Vec<f64> = scene
        .entries()
        .filter(|e| e.source().source_layer_index() == layer && !e.source().record().is_mask())
        .map(|e| e.layer_opacity())
        .collect();
    for raster in scene.rasters.iter().filter(|r| r.layer_index == layer) {
        let (_, chain) = scene.texts.parent_chains.place_image(layer, raster.source.clone()).unwrap();
        out.push(raster.source.opacity * chain.iter().map(|c| c.mat.op).product::<f64>());
    }
    for entry in scene.texts.entries.iter().filter(|t| t.layer_index == layer) {
        out.push(f64::from(entry.item.painted().next().expect("glyphs").1[3]) / 255.);
    }
    out
}

#[test]
fn every_kind_of_layer_takes_the_opacity_of_its_parents() {
    for child in CHILDREN {
        for parent in PARENTS {
            let what = format!("{child} following {parent}");
            let own = [("G", 50.), ("P", 50.), ("C", 80.)];
            let drawn = |c: Option<&'static str>, p: Option<&'static str>, own: &[(&str, f64)]| {
                Drawn::in_context(&owner(&faded(&[("C", child, c), ("P", parent, p), ("G", "null", None)], own)), "comp")
                    .unwrap_or_else(|e| panic!("{what}: {e}"))
            };
            let free = drawn(None, None, &own);
            let linked = drawn(Some("P"), Some("G"), &own);
            for (layer, mine, all) in [(0, 0.8, 0.2), (1, 0.5, 0.25)] {
                if layer == 1 && !draws(parent) {
                    continue;
                }
                for (drawn, want) in [(&free, mine), (&linked, all)] {
                    let got = opacities(drawn, layer);
                    assert!(got.iter().all(|o| (o - want).abs() < 0.003), "{what}, layer {layer}: painted at {got:?}, the baseline at {want}");
                }
                assert_points(&what, &linked.points(layer), &free.points(layer));
            }
            // A link alone changes nothing.
            assert_eq!(opacities(&drawn(Some("P"), Some("G"), &[]), 0), opacities(&drawn(None, None, &[]), 0), "{what}, opaque");
        }
    }
}

#[test]
fn the_placed_component_reads_no_inner_parent() {
    let page = |parent| Drawn::of(&owner(&faded(&[("C", "vector", parent), ("P", "empty", None)], &[("P", 50.), ("C", 80.)]))).unwrap();
    let (free, linked) = (page(None), page(Some("P")));
    let paint = |d: &Drawn| d.scene.components.paints.iter().map(|p| p.dab_opacity).collect::<Vec<_>>();
    assert_eq!(paint(&linked), vec![0.8]);
    assert_eq!(paint(&linked), paint(&free));
    assert_points("placed", &linked.points(0), &free.points(0));
}

/// A folder of an entered component gives its members its eye, its Solo and its time range, whatever they hold.
#[test]
fn a_member_follows_the_eye_solo_and_range_of_its_folder() {
    let cases = [
        ("shown", None, 0, true), ("hidden", None, 0, false), ("out of range", None, 0, false), ("out of range", None, 3, true),
        ("outer out of range", None, 0, false), ("hidden", Some("F"), 0, true), ("shown", Some("Z"), 0, false),
    ];
    for inked in [false, true] {
        for (change, solo, frame, want) in cases {
            let mut doc = Doc::of(&[("C", "vector", Some("F")), ("Z", "vector", None), ("F", "folder", Some("G")), ("G", "folder", None)]);
            match change {
                "hidden" => doc.layers[2]["visible"] = json!(false),
                "out of range" => doc.layers[2]["range"] = json!({"inPoint":3,"outPoint":4}),
                "outer out of range" => doc.layers[3]["range"] = json!({"inPoint":3,"outPoint":4}),
                _ => {}
            }
            let owner = owner(&if inked { brushed(doc, "C") } else { doc });
            let _solo = solo.map(|uid: &str| solo_view::enter("comp", &[uid.to_owned()]));
            assert_eq!(Drawn::shows(&owner, "comp", frame, 0), want, "inked {inked}, {change}, solo {solo:?}, frame {frame}");
        }
    }
}
