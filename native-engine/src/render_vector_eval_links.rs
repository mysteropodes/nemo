//! Parent links the engine cannot draw yet: a layer with bitmap-brush ink, as the child or as the parent (one that duplicates an
//! image or Text is not drawn at all yet, linked or not).
//! The link command refuses them, but a saved document can hold one, and a stroke can be added to a layer that is
//! already linked. One such layer must not leave the whole page undrawn: the frame is prepared from the same revision with only
//! the pose of those links cut, so the layer is drawn where it stands without a parent and everything else follows as usual. The
//! layer stays a member of its folder, whose eye, Solo, time range and place in the stack still hold for it. The Motion box read
//! answers a refusal for it (`cut_above`), which shows the notice of a layer that has no box yet.
use crate::evaluation::motion_parent_chain::CHAIN_NODE_LIMIT;
use crate::evaluation::object_vector_kernels::render_vector_eval::layer_joins;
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
    document.layers()[layer].pose_parent()
}

/// The parent links of one document, judged in one pass: every layer once, its parent before it. A link is drawn when the parent
/// can pose what follows it, a layer that holds a drawing can take that pose, and no more than `CHAIN_NODE_LIMIT` drawn links lead
/// up from the layer. A layer keeps its own link when only one further up is cut; a link in a loop is cut. Hidden layers are judged
/// like the others: the answer is kept with the document, and must not depend on the eyes a Solo view changes.
struct Links {
    /// Per layer: its own link is drawn, or it has none.
    drawn: Vec<bool>,
    /// Per layer: every link of its chain is drawn.
    whole: Vec<bool>,
    /// Without the cut, a frame could be left undrawn.
    blocking: bool,
}

impl Links {
    /// `None` for a document without a parent link.
    fn of(document: &ObjectDocument) -> Option<Self> {
        let layers = document.layers();
        if (0..layers.len()).all(|at| parent_of(document, at).is_none()) {
            return None;
        }
        let index = &SnapshotIndex::build(document);
        // The layers that turn what they place about their parents: a component, a duplicated layer.
        let instances = document.component_set().map_or(&[][..], |set| &set.instances);
        let duplicators = document.duplicator_set().map_or(&[][..], |set| &set.duplicators);
        let hosts = instances.iter().map(|i| (i.context_id(), i.layer_uid())).chain(duplicators.iter().map(|d| (d.context_id.as_str(), d.layer_uid.as_str())));
        let placing: std::collections::HashSet<&str> = hosts.filter(|(context, _)| *context == "scene-root").map(|(_, uid)| uid).collect();
        let mut links = Self { drawn: vec![true; layers.len()], whole: vec![true; layers.len()], blocking: false };
        let mut depth: Vec<Option<usize>> = vec![None; layers.len()];
        let mut poses: Vec<Option<bool>> = vec![None; layers.len()];
        let mut entered = vec![false; layers.len()];
        for start in 0..layers.len() {
            let mut path = Vec::new();
            let mut next = Some(start);
            while let Some(at) = next.filter(|&at| depth[at].is_none() && !entered[at]) {
                entered[at] = true;
                path.push(at);
                next = parent_of(document, at).and_then(|uid| index.layer(uid));
            }
            for at in path.into_iter().rev() {
                let Some(uid) = parent_of(document, at) else {
                    depth[at] = Some(0);
                    continue;
                };
                let above = index.layer(uid).and_then(|parent| Some((parent, depth[parent]? + 1)));
                let own = layers[at].layer_uid();
                let drawing = !index.layer_object_indices("scene-root", own).is_empty();
                let deep = above.is_some_and(|(_, depth)| depth > CHAIN_NODE_LIMIT);
                let drawn = above.is_some_and(|(parent, _)| {
                    !deep
                        && *poses[parent].get_or_insert_with(|| layer_joins(document, &target(uid), true, index))
                        && (!drawing || layer_joins(document, &target(own), false, index))
                });
                links.drawn[at] = drawn;
                links.whole[at] = drawn && above.is_some_and(|(parent, _)| links.whole[parent]);
                links.blocking |= deep || (!links.whole[at] && (drawing || placing.contains(own)));
                depth[at] = Some(above.filter(|_| drawn).map_or(0, |(_, depth)| depth));
            }
        }
        Some(links)
    }
}

/// Whether the layer can follow the parent it names and that parent can pose it, the parent's own chain included.
pub(crate) fn link_drawable(document: &ObjectDocument, layer: usize) -> bool {
    Links::of(document).is_none_or(|links| links.whole[layer])
}

/// Whether every drawing, placed component and duplicated layer can follow the parents it names, and no chain is too long.
/// Images and Text report their own chain.
pub(super) fn visible_links_drawable(document: &ObjectDocument) -> bool {
    Links::of(document).is_none_or(|links| !links.blocking)
}

/// The document without the pose of the links it cannot draw; `None` when it can draw them all.
fn without_undrawable_links(document: &ObjectDocument) -> Option<ObjectDocument> {
    let links = Links::of(document).filter(|links| links.drawn.contains(&false))?;
    let mut cut = document.clone();
    for (layer, _) in cut.layers.iter_mut().zip(links.drawn).filter(|(_, drawn)| !drawn) {
        layer.parent_pose_left_out = true;
    }
    Some(cut)
}

/// The revision to draw instead of `snapshot`, whose holders are not all consumed; its value is computed once per stored value.
pub(crate) fn drawable_revision(snapshot: &ObjectSnapshot) -> Option<ObjectSnapshot> {
    SnapshotIndex::of(snapshot)
        .cut_links(|| without_undrawable_links(snapshot.document()).map(|cut| snapshot.presentation(cut)))
        .map(|value| snapshot.presenting(value))
}

/// The revision the frames of `snapshot` are drawn from, when it is not `snapshot` itself.
pub(crate) fn drawn_revision(snapshot: &ObjectSnapshot) -> Option<ObjectSnapshot> {
    let consumed = SnapshotIndex::of(snapshot).flag("holders-consumed-with-motion", || {
        crate::evaluation::object_vector_kernels::render_vector_eval::params::holders_fully_consumed_with_motion(snapshot.document())
    });
    if consumed { None } else { drawable_revision(snapshot) }
}

/// Whether the frame is drawn without the link of this layer or of one of its ancestors.
pub(crate) fn cut_above(snapshot: &ObjectSnapshot, uid: &str) -> bool {
    let index = SnapshotIndex::of(snapshot);
    let document = snapshot.document();
    let Some(cut) = drawn_revision(snapshot) else {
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
