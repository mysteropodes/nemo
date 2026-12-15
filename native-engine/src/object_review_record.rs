//! #2371 Review view, slice 1: the team-review tags of one stroke, stored as the baseline writes them. `serP` (origin/main
//! app.js:699-733) keeps `ownerId`, `ownerName` and `ownerColor` (written by `tagOwner`, tools.js:1978), `revisionParentId`
//! (an active correction names the ghost it replaces), `isRevisionGhost` and `revisionAction` (the frozen "before" copy, or
//! a pending delete: `markDeleteAsRevision` writes only `'delete'`) and `preRevisionOpacity` (the opacity Reject restores;
//! the ghost's own opacity already holds the dimmed value). serP drops falsy strings and a false flag, so a present string
//! is non-empty and a present flag is `true`; `preRevisionOpacity` is written whenever it is defined, zero included.
//! Storage and admission live here; the export walkers leave the ghosts out (`object_export_review_ghost.rs`). Nothing
//! filters the viewport, stamps or forks on these tags yet.
use crate::object_document::{object_deserialize, Presence};
use serde::{Deserialize, Serialize};
use serde_json::Number;

/// The longest tag text admitted, in characters (a profile name is typed by the person; ids and colours are short).
pub(crate) const REVIEW_TEXT_MAX: usize = 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReviewTags {
    #[serde(skip_serializing_if = "Presence::missing")]
    pub(crate) owner_id: Presence<String>,
    #[serde(skip_serializing_if = "Presence::missing")]
    pub(crate) owner_name: Presence<String>,
    #[serde(skip_serializing_if = "Presence::missing")]
    pub(crate) owner_color: Presence<String>,
    #[serde(skip_serializing_if = "Presence::missing")]
    pub(crate) revision_parent_id: Presence<String>,
    #[serde(skip_serializing_if = "Presence::missing")]
    pub(crate) is_revision_ghost: Presence<bool>,
    #[serde(skip_serializing_if = "Presence::missing")]
    pub(crate) revision_action: Presence<String>,
    #[serde(skip_serializing_if = "Presence::missing")]
    pub(crate) pre_revision_opacity: Presence<Number>,
}
object_deserialize!(ReviewTags {
    #[serde(default)] owner_id: Presence<String>,
    #[serde(default)] owner_name: Presence<String>,
    #[serde(default)] owner_color: Presence<String>,
    #[serde(default)] revision_parent_id: Presence<String>,
    #[serde(default)] is_revision_ghost: Presence<bool>,
    #[serde(default)] revision_action: Presence<String>,
    #[serde(default)] pre_revision_opacity: Presence<Number>
});

impl ReviewTags {
    pub(crate) fn is_empty(&self) -> bool {
        self.owner_id.missing()
            && self.owner_name.missing()
            && self.owner_color.missing()
            && self.revision_parent_id.missing()
            && self.is_revision_ghost.missing()
            && self.revision_action.missing()
            && self.pre_revision_opacity.missing()
    }

    /// What the baseline serializer can write: non-empty bounded texts, a ghost flag that is only `true`, the only
    /// revision action `'delete'` and a finite pre-revision opacity. An empty member is omitted, never stored empty.
    pub(crate) fn valid(&self) -> bool {
        let text = |t: &Presence<String>| {
            t.value()
                .is_none_or(|s| !s.is_empty() && s.chars().count() <= REVIEW_TEXT_MAX)
        };
        !self.is_empty()
            && text(&self.owner_id)
            && text(&self.owner_name)
            && text(&self.owner_color)
            && text(&self.revision_parent_id)
            && self.is_revision_ghost.value().is_none_or(|flag| *flag)
            && self.revision_action.value().is_none_or(|a| a == "delete")
            && self
                .pre_revision_opacity
                .value()
                .is_none_or(|n| n.as_f64().is_some_and(f64::is_finite))
    }

    /// The baseline `BOOL_KEEP_DATA_ALL` subset (tools.js:6451): a Boolean, erase or Flatten island keeps the source's
    /// owner, never its revision link or ghost state. `None` when the source names no owner.
    pub(crate) fn owner_only(&self) -> Option<Self> {
        let out = Self {
            owner_id: self.owner_id.clone(),
            owner_name: self.owner_name.clone(),
            owner_color: self.owner_color.clone(),
            ..Self::default()
        };
        (!out.is_empty()).then_some(out)
    }
}

/// The first tag of a stored review member that the codec refuses on its own (a wrong type or a value `serP` never
/// writes), so an import refusal names that tag rather than the first one present.
pub(crate) fn first_invalid_tag(review: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    review
        .iter()
        .find(|(key, value)| {
            let one: serde_json::Map<_, _> = [((*key).clone(), (*value).clone())].into_iter().collect();
            serde_json::from_value::<ReviewTags>(one.into()).map_or(true, |tags| !tags.valid())
        })
        .map(|(key, _)| key.as_str())
}
