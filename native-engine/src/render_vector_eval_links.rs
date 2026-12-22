//! Parent links the engine cannot draw yet: a layer with bitmap-brush ink, or one that duplicates an image or Text, as the child
//! or as the parent.
//! The link command refuses them, but a saved document can hold one, and a stroke or a duplicator can be added to a layer that is
//! already linked. One such layer must not leave the whole page undrawn: the frame is prepared from the same revision with only
//! those links cut, so the layer is drawn where it stands without a parent and everything else follows as usual. The Motion box
//! read answers a refusal for it (`cut_above`), which shows the notice of a layer that has no box yet.
use crate::evaluation::object_vector_kernels::render_vector_eval::{ancestor_layer_motion_target, common_layer_motion_target};
use crate::object_document::{ObjectDocument, Presence, PropertyHolderTarget};
use crate::object_frame_packet::SnapshotIndex;
use crate::revision::ObjectSnapshot;

fn target(uid: &str) -> PropertyHolderTarget {
    PropertyHolderTarget {
        context_id: "scene-root".to_owned(),
        layer_uid: uid.to_owned(),
        stroke_id: Presence::Missing,
    }
}

fn parent_of(document: &ObjectDocument, layer: usize) -> Option<&str> {
    document.layers()[layer].parent_layer_uid.value().and_then(Option::as_deref)
}

/// Whether the layer can follow the parent it names and that parent can pose it, the parent's own link included.
pub(crate) fn link_drawable(document: &ObjectDocument, layer: usize) -> bool {
    let Some(parent) = parent_of(document, layer) else {
        return true;
    };
    let uid = document.layers()[layer].layer_uid();
    let shown = crate::object_frame_packet::solo_view::layer_visible("scene-root", document.layers(), &document.layers()[layer]);
    let drawing = shown && document.objects().iter().any(|record| record.target().layer_uid() == uid);
    ancestor_layer_motion_target(document, &target(parent)) && (!drawing || common_layer_motion_target(document, &target(uid)))
}

/// Whether every shown layer that turns its own geometry about its parents (a drawing, a placed component, a duplicated layer) can
/// follow the parent it names. Images and Text report their own chain.
pub(super) fn visible_links_drawable(document: &ObjectDocument) -> bool {
    let layers = document.layers();
    !(0..layers.len()).any(|at| {
        let uid = layers[at].layer_uid();
        parent_of(document, at).is_some()
            && crate::object_frame_packet::solo_view::layer_visible("scene-root", layers, &layers[at])
            && (document.objects().iter().any(|record| record.target().layer_uid() == uid)
                || document.component_set().is_some_and(|set| set.instance("scene-root", uid).is_some())
                || document.duplicator_set().is_some_and(|set| set.duplicator("scene-root", uid).is_some()))
            && !link_drawable(document, at)
    })
}

/// The document without the links it cannot draw; `None` when it can draw them all. Links are put back from the topmost parent
/// down, so a layer keeps its own link when only one further up is cut. A link in a loop is never reached and stays cut.
fn without_undrawable_links(document: &ObjectDocument) -> Option<ObjectDocument> {
    let mut cut = document.clone();
    let mut waiting: Vec<usize> = (0..document.layers().len()).filter(|&at| parent_of(document, at).is_some()).collect();
    for &at in &waiting {
        cut.layers[at].parent_layer_uid = Presence::Present(None);
    }
    let mut dropped = false;
    loop {
        let (ready, rest): (Vec<usize>, Vec<usize>) = waiting.iter().partition(|&&at| {
            !waiting.iter().any(|&other| Some(document.layers()[other].layer_uid()) == parent_of(document, at))
        });
        if ready.is_empty() {
            return (dropped || !rest.is_empty()).then_some(cut);
        }
        for at in ready {
            cut.layers[at].parent_layer_uid = document.layers()[at].parent_layer_uid.clone();
            if !link_drawable(&cut, at) {
                cut.layers[at].parent_layer_uid = Presence::Present(None);
                dropped = true;
            }
        }
        waiting = rest;
    }
}

/// The revision to draw instead of `snapshot`, whose holders are not all consumed; computed once per revision.
pub(crate) fn drawable_revision(snapshot: &ObjectSnapshot) -> Option<ObjectSnapshot> {
    SnapshotIndex::of(snapshot).cut_links(|| without_undrawable_links(snapshot.document()).map(|cut| snapshot.presenting(cut)))
}

/// Whether the frame is drawn without the link of this layer or of one of its ancestors.
pub(crate) fn cut_above(snapshot: &ObjectSnapshot, uid: &str) -> bool {
    let index = SnapshotIndex::of(snapshot);
    let document = snapshot.document();
    let consumed = index.flag("holders-consumed-with-motion", || {
        crate::evaluation::object_vector_kernels::render_vector_eval::params::holders_fully_consumed_with_motion(document)
    });
    let Some(cut) = (if consumed { None } else { drawable_revision(snapshot) }) else {
        return false;
    };
    let mut next = Some(uid);
    for _ in 0..=document.layers().len() {
        let Some(at) = next.and_then(|uid| index.layer(uid)) else {
            return false;
        };
        next = parent_of(document, at);
        if next.is_some() && parent_of(cut.document(), at).is_none() {
            return true;
        }
    }
    true
}
