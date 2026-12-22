//! The document builder of `object_parent_kinds.rs`: one layer of each kind, posed and parented, and the points a frame draws.
use crate::history::NativeObjectHistory;
use crate::object_codec::decode_storage_project;
use crate::object_document::FrameScopeKind;
use crate::object_frame_packet::{ObjectFramePacket, ObjectFrameSelector};
use crate::object_render_scene::{prepare_object_paint_plan, prepare_object_render_scene, ObjectRenderScene};
use serde_json::{json, Value};
use vello::kurbo::{BezPath, PathEl, Rect, Shape};

pub(super) type Point = [f64; 2];
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAADUlEQVR4nGNgYPgPBgAU9AX7uVYDfQAAAABJRU5ErkJggg==";

fn rect(layer: &str, stroke: &str, x: f64, y: f64, w: f64, h: f64) -> Value {
    let corner = |x: f64, y: f64| json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}});
    json!({"schemaVersion":1,"family":"editable-vector-path","target":target(layer, stroke),
        "geometry":{"kind":"cubic-path","closed":true,"coordinateSpace":"document-world","handleSpace":"relative",
            "segments":[corner(x, y), corner(x + w, y), corner(x + w, y + h), corner(x, y + h)]},
        "fill":{"kind":"solid","r":0.25,"g":0.5,"b":0.75,"a":1},
        "vector":{"stroke":null,"hasRealStroke":false,"strokeWidth":3,"strokeCap":"round","strokeJoin":"round","opacity":1}})
}
pub(super) fn target(layer: &str, stroke: &str) -> Value {
    json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":layer,"strokeId":stroke})
}
fn layer(uid: &str) -> Value {
    json!({"layerUid":uid,"name":uid,"visible":true,"locked":false,"color":"#5fa875","parentLayerUid":null,
        "timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root",
            "keys":[{"frame":0}],"samples":[]}})
}
fn image(target: Value, x: f64) -> Value {
    json!({"target":target,"item":{"assetId":"img","x":x + 50.,"y":50,"width":100,"height":60,"opacity":1}})
}
fn text(target: Value, x: f64) -> Value {
    json!({"target":target,"block":{"text":"Hi","font":{"kind":"bundled","fontKey":"Roboto-Regular"},"size":48,"color":"#112233",
        "align":"left","anchorTopLeft":{"x":x,"y":20}}})
}

/// A duplicator that puts four copies on a grid, 30 px apart each way.
pub(super) fn grid(uid: &str) -> Value {
    json!({"contextId":"scene-root","layerUid":uid,"duplicator":{"mode":"grid","rows":2,"cols":2,"spacingX":30,"spacingY":30}})
}

/// The layer also holds a bitmap-brush stroke.
pub(super) fn brushed(mut doc: Doc, uid: &str) -> Doc {
    doc.raster.push(json!({"target":target(uid, &format!("b{uid}")),"item":{"assetId":"ink","x":16,"y":16,"width":8,"height":8,
        "opacity":1,"isBitmapBrush":true,"isBrushTextureCopy":true,"brushGroupId":"ink"}}));
    doc.element(uid, &format!("b{uid}"), 1);
    doc
}
/// The layer holds a bitmap-brush stroke on its drawing of frame 3: it can neither follow nor pose, and frame 0 draws no ink.
pub(super) fn inked_later(mut doc: Doc, uid: &str) -> Doc {
    let at = doc.layers.iter().position(|l| l["layerUid"] == uid).unwrap();
    doc.layers[at]["timing"]["keys"] = json!([{"frame":0},{"frame":3}]);
    let mut ink = brushed(Doc::default(), uid).raster.remove(0);
    ink["target"]["frameScope"]["frame"] = json!(3);
    doc.raster.push(ink);
    doc.later.push(json!({"layerUid":uid,"strokeId":format!("b{uid}"),"naturalPosition":0,"order":{}}));
    doc
}

/// A document of `(uid, kind, parent)` layers in paint order, each kind's content 200 px right of the previous one's.
#[derive(Default)]
pub(super) struct Doc {
    pub(super) layers: Vec<Value>,
    pub(super) objects: Vec<Value>,
    pub(super) raster: Vec<Value>,
    pub(super) text: Vec<Value>,
    pub(super) elements: Vec<Value>,
    pub(super) components: Vec<Value>,
    pub(super) instances: Vec<Value>,
    pub(super) contexts: Vec<Value>,
    pub(super) holders: Vec<Value>,
    pub(super) later: Vec<Value>,
    pub(super) duplicators: Vec<Value>,
    /// Video placements; a document with one is opened as a project file.
    pub(super) videos: Vec<Value>,
}
impl Doc {
    pub(super) fn of(spec: &[(&str, &str, Option<&str>)]) -> Self {
        let mut doc = Self::default();
        for (at, (uid, kind, parent)) in spec.iter().enumerate() {
            doc.add(uid, kind, *parent, at as f64 * 200.);
        }
        doc
    }
    pub(super) fn element(&mut self, uid: &str, stroke: &str, at: u32) {
        self.elements.push(json!({"layerUid":uid,"strokeId":stroke,"naturalPosition":at,"order":{}}));
    }
    fn add(&mut self, uid: &str, kind: &str, parent: Option<&str>, x: f64) {
        let mut l = layer(uid);
        l["parentLayerUid"] = json!(parent);
        let (a, b) = (format!("a{uid}"), format!("b{uid}"));
        let mut drawn = 0;
        for part in kind.split('+') {
            let stroke = if drawn == 0 { a.clone() } else { b.clone() };
            match part {
                "vector" => self.objects.push(rect(uid, &stroke, x, 20., 100., 60.)),
                "mask" => {
                    let mut o = rect(uid, &stroke, x - 10., 10., 90., 80.);
                    o["vectorExt"] = json!({"isMask":true,"maskMode":"intersect"});
                    self.objects.push(o);
                }
                "copied" => {
                    self.objects.push(rect(uid, &stroke, x, 20., 100., 60.));
                    self.duplicators.push(grid(uid));
                }
                "dabbed" => {
                    let mut o = rect(uid, &stroke, x, 20., 100., 60.);
                    o["vectorExt"] = json!({"brushTexture":{"brushGroupId":format!("g{uid}"),"brushTexturePreset":"chalk-round",
                        "preTextureOpacity":1,"strokeSeed":7}});
                    self.objects.push(o);
                }
                "image" => self.raster.push(image(target(uid, &stroke), x + 30.)),
                "text" => self.text.push(text(target(uid, &stroke), x + 40.)),
                "component" | "imagecomponent" | "textcomponent" => {
                    self.component(uid, part, x);
                    continue;
                }
                "null" | "folder" => {
                    l["isNullLayer"] = json!(true);
                    l["nullPos"] = json!([x + 50., 55]);
                    if part == "folder" {
                        l["isFolderLayer"] = json!(true);
                    }
                    continue;
                }
                "guide" => {
                    l["isGuideLayer"] = json!(true);
                    l["guidePos"] = json!([x + 50., 55]);
                    l["guideOrientation"] = json!("v");
                    continue;
                }
                "effect" => {
                    l["isEffectLayer"] = json!(true);
                    l["effects"] = json!([]);
                    continue;
                }
                "widget" => {
                    l["widget"] = json!({"kind":"slider","x":{"key":"k","min":0,"max":1}});
                    continue;
                }
                "empty" => continue,
                "video" => {
                    self.videos.push(json!({"id":format!("p{uid}"),"assetId":"v1","offsetFrames":0,
                        "target":{"kind":"drawing","contextId":"scene-root","layerUid":uid}}));
                    continue;
                }
                other => panic!("{other}"),
            }
            self.element(uid, &stroke, drawn);
            drawn += 1;
        }
        self.layers.push(l);
    }
    /// An instance whose component holds a rectangle, and an image or a text block beside it.
    fn component(&mut self, uid: &str, kind: &str, x: f64) {
        let symbol = format!("symbol{uid}");
        let at = |stroke: &str| {
            let mut t = target("inner", stroke);
            t["contextId"] = json!(symbol);
            t
        };
        let mut o = rect("inner", "ink", x, 20., 80., 50.);
        o["target"] = at("ink");
        let mut elements = vec![json!({"layerUid":"inner","strokeId":"ink","naturalPosition":0,"order":{}})];
        if kind != "component" {
            elements.push(json!({"layerUid":"inner","strokeId":"item","naturalPosition":1,"order":{}}));
        }
        match kind {
            "imagecomponent" => self.raster.push(image(at("item"), x + 20.)),
            "textcomponent" => self.text.push(text(at("item"), x + 30.)),
            _ => {}
        }
        self.components.push(json!({"symbolId":symbol,"totalFrames":8,"layers":[layer("inner")],"objects":[o]}));
        self.instances.push(json!({"contextId":"scene-root","layerUid":uid,"symbolId":symbol,"symPlayMode":"loop"}));
        self.contexts.push(json!({"contextId":symbol,"layers":[{"layerUid":"inner","naturalPosition":0,"order":{}}],
            "scopes":[{"frameScope":{"kind":"authored","frame":0},"elements":elements}]}));
    }
    pub(super) fn pose(mut self, uid: &str, pose: &Pose) -> Self {
        self.holders.push(json!({"target":{"contextId":"scene-root","layerUid":uid},"properties":[
            {"property":"position","static":pose.position},{"property":"anchor","static":pose.anchor},
            {"property":"rotation","static":[pose.rotation]},{"property":"scale","static":pose.scale},
            {"property":"opacity","static":[pose.opacity]}]}));
        self
    }
    pub(super) fn json(&self) -> Value {
        let order: Vec<Value> = self
            .layers
            .iter()
            .enumerate()
            .map(|(n, l)| json!({"layerUid":l["layerUid"],"naturalPosition":n,"order":{}}))
            .collect();
        let mut contexts = vec![json!({"contextId":"scene-root","layers":order,
            "scopes":[{"frameScope":{"kind":"authored","frame":0},"elements":self.elements}]})];
        if !self.later.is_empty() {
            contexts[0]["scopes"].as_array_mut().unwrap().push(json!({"frameScope":{"kind":"authored","frame":3},"elements":self.later}));
        }
        contexts.extend(self.contexts.iter().cloned());
        let mut doc = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":8,"layers":self.layers,
            "objects":self.objects,"compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,
                "documentFormatVersion":2,"migration":"explicit-plan-required","referencePolicy":"unresolved","contexts":contexts}});
        if !self.holders.is_empty() {
            doc["propertyHolders"] = json!(self.holders);
        }
        if !self.raster.is_empty() {
            doc["items"]["raster"] = json!(self.raster);
        }
        if !self.text.is_empty() {
            doc["items"]["text"] = json!(self.text);
        }
        if !self.components.is_empty() {
            doc["componentTables"] = json!({"components":{"format":"nemo.native-component-set","formatVersion":1,
                "components":self.components,"instances":self.instances}});
        }
        if !self.duplicators.is_empty() {
            doc["componentTables"]["duplicators"] = json!({"format":"nemo.native-duplicator-set","formatVersion":1,
                "duplicators":self.duplicators,"effectorLayers":[]});
        }
        doc
    }
    pub(super) fn owner(&self) -> NativeObjectHistory {
        if !self.videos.is_empty() {
            let mut assets = vec![json!({"id":"v1","name":"take","kind":"video","source":{"kind":"linked","locator":"clips/one.mov"}})];
            if !self.raster.is_empty() {
                assets.push(json!({"id":"img","name":"Plate","kind":"image","source":{"kind":"embedded","mediaType":"image/png",
                    "encoding":"base64","data":PNG}}));
            }
            let ids: Vec<&Value> = assets.iter().map(|a| &a["id"]).collect();
            let project = json!({"format":"nemo.native-project-document","formatVersion":2,
                "project":{"canvasW":800,"canvasH":600,"fps":24},"drawing":self.json(),"viewportReference":null,
                "assetInventory":{"assetIds":ids,"placements":self.videos},"assets":assets});
            return NativeObjectHistory::from_project_file("parent-kinds", project.to_string().as_bytes()).unwrap();
        }
        let project = decode_storage_project(self.json().to_string().as_bytes()).unwrap_or_else(|e| panic!("decode {e:?}"));
        if self.duplicators.is_empty() {
            return NativeObjectHistory::new("parent-kinds", project).unwrap();
        }
        // Copies are placed from the canvas size of a project.
        let metadata = crate::object_document::ProjectMetadata::new(800, 600, 24.).unwrap();
        NativeObjectHistory::from_admitted_project("parent-kinds", crate::object_document::ProjectEnvelope::no_media(metadata, project)).unwrap()
    }
    pub(super) fn draw(&self) -> Result<Drawn, String> {
        Drawn::of(&self.owner())
    }
    /// The `parentAffine` of layer C's box.
    pub(super) fn box_affine(&self) -> Result<[f64; 6], &'static str> {
        let owner = self.owner();
        let pin = owner.acquire_snapshot(owner.content_revision()).unwrap();
        crate::object_snapshot::object_parent_pivot_read::layer_ancestor_affine(&pin, "scene-root", "C", 0)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub(super) position: Point,
    pub(super) anchor: Point,
    pub(super) rotation: f64,
    pub(super) scale: Point,
    pub(super) opacity: f64,
}
pub(super) const MOVED: Pose = Pose { position: [50., -10.], anchor: [0., 0.], rotation: 0., scale: [100., 100.], opacity: 100. };
pub(super) const POSED: Pose = Pose { position: [50., -10.], anchor: [7., 4.], rotation: 30., scale: [150., 150.], opacity: 50. };
pub(super) const OWN: Pose = Pose { position: [-12., 9.], anchor: [3., -5.], rotation: -20., scale: [80., 80.], opacity: 100. };
impl Pose {
    /// The baseline rule for one point: scale in the pivot's frame, turn, then move.
    pub(super) fn apply(&self, centre: Point, p: Point) -> Point {
        let pivot = [centre[0] + self.anchor[0], centre[1] + self.anchor[1]];
        let (s, c) = self.rotation.to_radians().sin_cos();
        let (x, y) = ((p[0] - pivot[0]) * self.scale[0] / 100., (p[1] - pivot[1]) * self.scale[1] / 100.);
        [pivot[0] + c * x - s * y + self.position[0], pivot[1] + s * x + c * y + self.position[1]]
    }
}

/// What one frame draws through the route the desktop preview and export share (the owner's Motion packet, one retained scene).
pub(super) struct Drawn {
    pub(super) packet: ObjectFramePacket,
    pub(super) scene: ObjectRenderScene,
}
impl Drawn {
    pub(super) fn of(owner: &NativeObjectHistory) -> Result<Self, String> {
        Self::in_context(owner, "scene-root")
    }
    /// The scene, or an entered component by its symbol id.
    pub(super) fn in_context(owner: &NativeObjectHistory, context: &str) -> Result<Self, String> {
        Self::at(owner, context, 0)
    }
    pub(super) fn at(owner: &NativeObjectHistory, context: &str, frame: u32) -> Result<Self, String> {
        Self::packet(owner, context, frame, |packet, selector| {
            let scene = prepare_object_render_scene(&packet, selector).map_err(|e| format!("scene: {e:?}"))?;
            prepare_object_paint_plan(&scene, selector).map_err(|e| format!("plan: {e:?}"))?;
            Ok(Self { packet, scene })
        })
    }
    /// Whether the frame holds a stroke, image or ink of the layer, or items it places.
    pub(super) fn shows(owner: &NativeObjectHistory, context: &str, frame: u32, layer: usize) -> bool {
        let held = Self::packet(owner, context, frame, |packet, _| {
            Ok(packet.records().any(|r| r.source_layer_index() == layer) || packet.raster_records().any(|r| r.layer_index() == layer))
        });
        held.unwrap_or_else(|e| panic!("{e}")) || Self::at(owner, context, frame).is_ok_and(|drawn| !drawn.points(layer).is_empty())
    }
    fn packet<T>(
        owner: &NativeObjectHistory,
        context: &str,
        frame: u32,
        read: impl FnOnce(ObjectFramePacket, &ObjectFrameSelector<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let pin = owner.acquire_snapshot(owner.content_revision()).unwrap();
        let selector = ObjectFrameSelector {
            instance_id: pin.instance_id(),
            document_id: pin.document_id(),
            content_revision: pin.content_revision(),
            document_snapshot_id: pin.snapshot_id(),
            context_id: context,
            scope_kind: FrameScopeKind::Authored,
            frame,
        };
        let packet = crate::object_expression_runtime::prepare_object_motion_exposure_frame_for_owner(owner, &pin, &selector, &mut None)
            .map_err(|e| format!("packet: {e}"))?;
        read(packet, &selector)
    }
    /// Every path the layer draws, in producer order: contours (masks included), images as their turned rect, glyphs, placed items.
    pub(super) fn paths(&self, layer: usize) -> Vec<BezPath> {
        let copies = &self.scene.duplicators;
        // A duplicated layer shows its copies, never the drawing they are made of.
        let mut out: Vec<BezPath> = self
            .scene
            .entries()
            .filter(|e| e.source().source_layer_index() == layer && !copies.is_host(layer))
            .map(|e| e.path().clone())
            .collect();
        out.extend(copies.paints.iter().filter(|p| p.layer_index == layer).map(|p| p.path.clone()));
        for raster in self.scene.rasters.iter().filter(|r| r.layer_index == layer) {
            let r = if raster.placed {
                raster.source.rect
            } else {
                let (source, chain) = self.scene.texts.parent_chains.place_image(layer, raster.source.clone()).unwrap();
                crate::evaluation::motion_parent_chain::apply_chain_to_image_rect(&source.rect, &chain).0
            };
            let (cx, cy) = (r.x + r.width / 2., r.y + r.height / 2.);
            let (s, c) = r.rotation.to_radians().sin_cos();
            let mut path = BezPath::new();
            for (i, (sx, sy)) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].into_iter().enumerate() {
                let (x, y) = (sx * r.width / 2., sy * r.height / 2.);
                let p = (cx + c * x - s * y, cy + s * x + c * y);
                if i == 0 { path.move_to(p) } else { path.line_to(p) }
            }
            out.push(path);
        }
        for entry in self.scene.texts.entries.iter().filter(|t| t.layer_index == layer) {
            out.extend(entry.item.painted().map(|(c, _)| c.contour.path().clone()));
        }
        out.extend(self.scene.components.paints.iter().filter(|p| p.host_layer_index == layer).map(|p| p.path.clone()));
        out
    }
    pub(super) fn points(&self, layer: usize) -> Vec<Point> {
        let of = |p: vello::kurbo::Point| [p.x, p.y];
        self.paths(layer)
            .iter()
            .flat_map(|path| path.elements().to_vec())
            .flat_map(|el| match el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![of(p)],
                PathEl::QuadTo(a, b) => vec![of(a), of(b)],
                PathEl::CurveTo(a, b, c) => vec![of(a), of(b), of(c)],
                PathEl::ClosePath => vec![],
            })
            .collect()
    }
    pub(super) fn bounds(&self, layer: usize) -> Rect {
        self.paths(layer).iter().map(Shape::bounding_box).reduce(|a, b| a.union(b)).expect("the layer draws")
    }
}
