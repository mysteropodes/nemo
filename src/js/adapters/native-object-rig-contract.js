/* Public v2 contract of the lane-3 object operations: image mesh edit, widget create / write / settings, rig edit and
 * rig pose, and the U36 Labs operations (speed lines, boil, follow-path, reference fill, ping-pong, retime, interval, move to layer). Pure validation with the interface of the font contract (admitted, requiresRevision, payload, result,
 * correlate, paths); `compose(base)` joins another contract of that interface. The legacy shapes came from the
 * historical tools/spec.js table. Binding shapes are source-derived additions shared with Rust and the schema;
 * that generator is absent. The original corpus stays unchanged, with separate binding agreement controls.
 * No owner, writer or host: the native owner stays the only authority and repeats every rule on original bytes. */
(function (root, factory) {
  // #2358: the motion-arc read, the read half of tween.arc, rides this lane into the public adapter (native-application.js).
  const arcs = typeof module === 'object' && module.exports ? require('./native-tween-arcs-contract.js') : root.NemoNativeTweenArcsContract;
  const api = factory(arcs);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeObjectRigContract = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Arcs) {
  'use strict';

  const PREFIX = 'command.document.object.';
  const SPEC = {
    "image.mesh.edit": {"command":"object.image.mesh.edit","result":"command","node":{"t":"oneOf","cases":[{"t":"obj","req":{"meshId":{"t":"str","min":1,"max":128},"action":{"t":"union","by":"kind","cases":{"setOffset":{"req":{"index":{"t":"int","min":0,"max":4294967295},"du":{"t":"num","abs":1000000000},"dv":{"t":"num","abs":1000000000}}},"resetOffsets":{"req":{}},"setOutline":{"req":{"outline":{"t":"arr","of":{"t":"pair","abs":4},"min":3,"max":512,"perimeter":16}},"opt":{"cols":{"t":"int","min":1,"max":64},"rows":{"t":"int","min":1,"max":64}}},"setDensity":{"req":{"cols":{"t":"int","min":1,"max":64},"rows":{"t":"int","min":1,"max":64}}}}}}},{"t":"obj","req":{"action":{"t":"union","by":"kind","cases":{"attach":{"req":{"target":{"t":"obj","req":{"contextId":{"t":"str","min":1},"frameScope":{"t":"obj","req":{"kind":{"t":"enum","v":["authored","reference"]},"frame":{"t":"int","min":0,"max":4294967295}}},"layerUid":{"t":"str","min":1},"strokeId":{"t":"str","min":1}}},"mesh":{"t":"obj","req":{"outline":{"t":"arr","of":{"t":"pair"},"min":0},"verts":{"t":"arr","of":{"t":"pair"},"min":0},"tris":{"t":"arr","of":{"t":"int","min":0,"max":4294967295},"min":0}},"opt":{"offsets":{"t":"arr","of":{"t":"pair"},"min":0},"cols":{"t":"int","min":1,"max":64},"rows":{"t":"int","min":1,"max":64}}}}},"detach":{"req":{"target":{"t":"obj","req":{"contextId":{"t":"str","min":1},"frameScope":{"t":"obj","req":{"kind":{"t":"enum","v":["authored","reference"]},"frame":{"t":"int","min":0,"max":4294967295}}},"layerUid":{"t":"str","min":1},"strokeId":{"t":"str","min":1}}}}},"propagate":{"req":{"target":{"t":"obj","req":{"contextId":{"t":"str","min":1},"frameScope":{"t":"obj","req":{"kind":{"t":"enum","v":["authored","reference"]},"frame":{"t":"int","min":0,"max":4294967295}}},"layerUid":{"t":"str","min":1},"strokeId":{"t":"str","min":1}}},"meshId":{"t":"oneOf","cases":[{"t":"str","min":0},{"t":"null"}]}}},"releaseIfUnused":{"req":{"meshId":{"t":"str","min":0}}},"duplicate":{"req":{"contextId":{"t":"str","min":1},"layerUid":{"t":"str","min":1}}}}}}}]}},
    "widget.create": {"command":"object.widget.create","result":"created","node":{"t":"obj","req":{"kind":{"t":"enum","v":["joystick","slider"]},"name":{"t":"str","min":0},"pos":{"t":"pair","abs":1000000000}}}},
    "widget.write": {"command":"object.widget.write","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1},"frame":{"t":"num"},"to":{"t":"union","by":"kind","cases":{"local":{"req":{"point":{"t":"pair","abs":1000000000}}},"world":{"req":{"point":{"t":"pair","abs":1000000000},"anchor":{"t":"pair","abs":1000000000},"angleDegrees":{"t":"num","abs":1000000000}}},"rest":{"req":{}}}}}}},
    "widget.settings": {"command":"object.widget.settings","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1},"set":{"t":"obj","opt":{"pos":{"t":"pair","abs":1000000000},"size":{"t":"pair","abs":1000000000},"x":{"t":"obj","opt":{"min":{"t":"num","abs":1000000000},"max":{"t":"num","abs":1000000000},"rest":{"t":"num","abs":1000000000},"label":{"t":"str","min":0}},"minMembers":1},"y":{"t":"obj","opt":{"min":{"t":"num","abs":1000000000},"max":{"t":"num","abs":1000000000},"rest":{"t":"num","abs":1000000000},"label":{"t":"str","min":0}},"minMembers":1}},"minMembers":1}}}},
    "rig.edit": {"command":"object.rig.edit","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":128},"action":{"t":"union","by":"kind","cases":{"drawBone":{"req":{"segments":{"t":"arr","of":{"t":"obj","req":{"point":{"t":"pair","abs":1000000000},"handleIn":{"t":"pair","abs":1000000000},"handleOut":{"t":"pair","abs":1000000000}}},"min":2,"max":256},"closed":{"t":"bool"}},"opt":{"boneId":{"t":"str","min":1,"max":128}}},"moveSegment":{"req":{"boneId":{"t":"str","min":1,"max":128},"vi":{"t":"int","min":0,"max":4294967295},"part":{"t":"enum","v":["point","handleIn","handleOut"]},"to":{"t":"pair","abs":1000000000}},"opt":{"breakTangent":{"t":"bool"}}},"setBoneRadius":{"req":{"boneId":{"t":"str","min":1,"max":128},"radius":{"t":"num","abs":1000000000}}},"bindStroke":{"req":{"strokeId":{"t":"str","min":1,"max":128},"frame":{"t":"int","min":0,"max":4294967295}},"opt":{"boneIds":{"t":"arr","of":{"t":"str","min":1,"max":128},"min":0},"radius":{"t":"num","min":0,"abs":1000000000},"rotate":{"t":"bool"},"softness":{"t":"num","abs":1000000000}}},"bindMesh":{"req":{"meshId":{"t":"str","min":1,"max":128}},"opt":{"frame":{"t":"int","min":0,"max":4294967295},"boneIds":{"t":"arr","of":{"t":"str","min":1,"max":128},"min":0},"radius":{"t":"num","min":0,"abs":1000000000},"rotate":{"t":"bool"},"softness":{"t":"num","abs":1000000000}}},"autoAssign":{"req":{"frame":{"t":"int","min":0,"max":4294967295}},"opt":{"defaultRadius":{"t":"num","min":0,"abs":1000000000},"rotate":{"t":"bool"},"softness":{"t":"num","abs":1000000000},"paths":{"t":"bool"},"meshes":{"t":"bool"}}},"setWeight":{"req":{"target":{"t":"obj","opt":{"strokeId":{"t":"str","min":1,"max":128},"meshId":{"t":"str","min":1,"max":128}},"xor":["strokeId","meshId"]},"vertex":{"t":"int","min":0,"max":4294967295},"entry":{"t":"int","min":0,"max":4294967295},"percent":{"t":"num","abs":1000000000}}},"addWeight":{"req":{"target":{"t":"obj","opt":{"strokeId":{"t":"str","min":1,"max":128},"meshId":{"t":"str","min":1,"max":128}},"xor":["strokeId","meshId"]},"vertex":{"t":"int","min":0,"max":4294967295},"boneId":{"t":"str","min":1,"max":128}}},"removeWeight":{"req":{"target":{"t":"obj","opt":{"strokeId":{"t":"str","min":1,"max":128},"meshId":{"t":"str","min":1,"max":128}},"xor":["strokeId","meshId"]},"vertex":{"t":"int","min":0,"max":4294967295},"entry":{"t":"int","min":0,"max":4294967295}}},"resetWeights":{"req":{"target":{"t":"obj","opt":{"strokeId":{"t":"str","min":1,"max":128},"meshId":{"t":"str","min":1,"max":128}},"xor":["strokeId","meshId"]},"vertex":{"t":"int","min":0,"max":4294967295}},"opt":{"radius":{"t":"num","min":0,"abs":1000000000},"softness":{"t":"num","min":0,"max":1}}},"setIk":{"req":{"root":{"t":"obj","req":{"boneId":{"t":"str","min":1,"max":128},"vi":{"t":"int","min":0,"max":4294967295}}},"joint":{"t":"obj","req":{"boneId":{"t":"str","min":1,"max":128},"vi":{"t":"int","min":0,"max":4294967295}}},"end":{"t":"obj","req":{"boneId":{"t":"str","min":1,"max":128},"vi":{"t":"int","min":0,"max":4294967295}}}},"opt":{"flip":{"t":"bool"}}},"dragIk":{"req":{"end":{"t":"obj","req":{"boneId":{"t":"str","min":1,"max":128},"vi":{"t":"int","min":0,"max":4294967295}}},"to":{"t":"pair","abs":1000000000}}},"removeIk":{"req":{"endKey":{"t":"str","min":1,"max":160}}},"removeBone":{"req":{"boneId":{"t":"str","min":1,"max":128}}},"removeBind":{"req":{"target":{"t":"obj","opt":{"strokeId":{"t":"str","min":1,"max":128},"meshId":{"t":"str","min":1,"max":128}},"xor":["strokeId","meshId"]}}}}}}}},
    "rig.pose": {"command":"object.rig.pose","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":128},"action":{"t":"union","by":"kind","cases":{"reset":{"req":{}},"commit":{"req":{"frame":{"t":"int","min":0,"max":4294967295}}}}}}}},
    "labs.speedLines": {"command":"object.labs.speedLines","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":256},"frame":{"t":"int","min":0,"max":4294967295},"cx":{"t":"num","abs":10000000},"cy":{"t":"num","abs":10000000},"count":{"t":"int","min":3,"max":400},"r0":{"t":"num","abs":10000000},"r1":{"t":"num","abs":10000000},"jitter":{"t":"num","min":0,"max":1},"seed":{"t":"int","min":0,"max":4294967295},"color":{"t":"arr","min":4,"max":4,"of":{"t":"num","min":0,"max":1}},"brushSize":{"t":"num","min":0,"max":10000},"opacity":{"t":"num","min":0,"max":1}}}},
    "labs.boil": {"command":"object.labs.boil","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":256},"frame":{"t":"int","min":0,"max":4294967295},"frames":{"t":"int","min":1,"max":24},"amplitude":{"t":"num","min":0.2,"max":1000000},"seedStep":{"t":"int","min":-4294967295,"max":4294967295}}}},
    "labs.followPath": {"command":"object.labs.followPath","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":256},"frame":{"t":"int","min":0,"max":4294967295},"pathId":{"t":"str","min":1,"max":256},"strokeIds":{"t":"arr","min":1,"max":256,"of":{"t":"str","min":1,"max":256}},"frames":{"t":"int","min":2,"max":120},"ease":{"t":"enum","v":["linear","in","out","inout"]},"removeTrajectory":{"t":"bool"}}}},
    "labs.referenceFill": {"command":"object.labs.referenceFill","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":256},"frame":{"t":"int","min":0,"max":4294967295},"point":{"t":"pair","abs":1000000000000},"color":{"t":"str","min":9,"max":9},"opacity":{"t":"num","min":0,"max":1}}}},
    "labs.pingpong": {"command":"object.labs.pingpong","result":"command","node":{"t":"obj","req":{"fromLayer":{"t":"str","min":1,"max":256},"toLayer":{"t":"str","min":1,"max":256},"fromFrame":{"t":"int","min":0,"max":4294967295},"toFrame":{"t":"int","min":0,"max":4294967295},"times":{"t":"int","min":1,"max":50}}}},
    "labs.retime": {"command":"object.labs.retime","result":"command","node":{"t":"obj","req":{"fromLayer":{"t":"str","min":1,"max":256},"toLayer":{"t":"str","min":1,"max":256},"fromFrame":{"t":"int","min":0,"max":4294967295},"toFrame":{"t":"int","min":0,"max":4294967295},"spacing":{"t":"int","min":1,"max":12}}}},
    "labs.interval": {"command":"object.labs.interval","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":256},"fromFrame":{"t":"int","min":0,"max":4294967295},"toFrame":{"t":"int","min":0,"max":4294967295},"count":{"t":"int","min":1,"max":999},"ease":{"t":"enum","v":["linear","in","out","inout"]}}}},
    "labs.moveToLayer": {"command":"object.labs.moveToLayer","result":"command","node":{"t":"obj","req":{"fromLayer":{"t":"str","min":1,"max":256},"toLayer":{"t":"str","min":1,"max":256},"frame":{"t":"int","min":0,"max":4294967295},"strokeIds":{"t":"arr","min":1,"max":256,"of":{"t":"str","min":1,"max":256}}}}},
    "tween.generate": {"command":"object.tween.generate","result":"command","node":{"t":"oneOf","cases":[{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}},{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255},"starts":{"t":"arr","of":{"t":"int","min":0,"max":4294967295},"min":0,"max":4096}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}},{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255},"selection":{"t":"arr","of":{"t":"int","min":0,"max":4294967295},"min":0,"max":4096}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}}]}},
    "tween.regenerate": {"command":"object.tween.regenerate","result":"command","node":{"t":"oneOf","cases":[{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}},{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255},"starts":{"t":"arr","of":{"t":"int","min":0,"max":4294967295},"min":0,"max":4096}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}},{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255},"selection":{"t":"arr","of":{"t":"int","min":0,"max":4294967295},"min":0,"max":4096}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}}]}},
    "tween.split": {"command":"object.tween.split","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255},"frame":{"t":"int","min":0,"max":4294967295}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}}},
    "tween.reassign": {"command":"object.tween.reassign","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255},"span":{"t":"obj","req":{"from":{"t":"int","min":0,"max":4294967295},"to":{"t":"int","min":0,"max":4294967295},"overrides":{"t":"arr","min":0,"max":128,"of":{"t":"obj","req":{"bId":{"t":"str","min":1,"max":255}},"opt":{"aId":{"t":"str","min":1,"max":255},"aIds":{"t":"arr","of":{"t":"str","min":1,"max":255},"min":1,"max":128}},"xor":["aId","aIds"]}}},"opt":{"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256},"manualStrokes":{"t":"arr","of":{"t":"str","min":1,"max":255},"min":0,"max":128}}}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}}},
    "tween.arc": {"command":"object.tween.arc","result":"command","node":{"t":"oneOf","cases":[{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255},"arc":{"t":"obj","req":{"from":{"t":"int","min":0,"max":4294967295},"to":{"t":"int","min":0,"max":4294967295},"matchIndex":{"t":"int","min":-4096,"max":4096},"which":{"t":"enum","v":["out","in"]},"offset":{"t":"oneOf","cases":[{"t":"pair","abs":1000000000},{"t":"null"}]}}}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}},{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255},"starts":{"t":"arr","of":{"t":"int","min":0,"max":4294967295},"min":0,"max":4096},"arc":{"t":"obj","req":{"from":{"t":"int","min":0,"max":4294967295},"to":{"t":"int","min":0,"max":4294967295},"matchIndex":{"t":"int","min":-4096,"max":4096},"which":{"t":"enum","v":["out","in"]},"offset":{"t":"oneOf","cases":[{"t":"pair","abs":1000000000},{"t":"null"}]}}}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}},{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":255},"selection":{"t":"arr","of":{"t":"int","min":0,"max":4294967295},"min":0,"max":4096},"arc":{"t":"obj","req":{"from":{"t":"int","min":0,"max":4294967295},"to":{"t":"int","min":0,"max":4294967295},"matchIndex":{"t":"int","min":-4096,"max":4096},"which":{"t":"enum","v":["out","in"]},"offset":{"t":"oneOf","cases":[{"t":"pair","abs":1000000000},{"t":"null"}]}}}},"opt":{"contextId":{"t":"str","min":1,"max":128},"options":{"t":"obj","req":{"resamplePoints":{"t":"int","min":2,"max":256},"step":{"t":"int","min":1,"max":999},"skipManual":{"t":"bool"},"easing":{"t":"arr","of":{"t":"obj","req":{"x":{"t":"num","min":0,"max":1},"y":{"t":"num"}},"opt":{"tx":{"t":"num"},"ty":{"t":"num"}}},"min":0,"max":256}}}}}]}},
    "property.preset.apply": {"command":"object.property.preset.apply","result":"command","node":{"t":"obj","req":{"target":{"t":"obj","req":{"contextId":{"t":"str","min":1,"max":256},"layerUid":{"t":"str","min":1,"max":256}}},"properties":{"t":"arr","min":1,"max":5,"of":{"t":"obj","req":{"property":{"t":"enum","v":["position","anchor","rotation","scale","opacity"]},"keys":{"t":"arr","min":0,"max":512,"of":{"t":"obj","req":{"frame":{"t":"num","abs":1000000000},"v":{"t":"arr","min":1,"max":4,"of":{"t":"num","abs":1000000000}}},"opt":{"hold":{"t":"bool"},"lockTo":{"t":"enum","v":["in","out","layer"]},"curvePoints":{"t":"arr","min":0,"max":64,"of":{"t":"obj","req":{"x":{"t":"num","abs":1000000000},"y":{"t":"num","abs":1000000000}},"opt":{"tx":{"t":"num","abs":1000000000},"ty":{"t":"num","abs":1000000000}}}},"hIn":{"t":"arr","min":2,"max":2,"of":{"t":"num","abs":1000000000}},"hOut":{"t":"arr","min":2,"max":2,"of":{"t":"num","abs":1000000000}}}}}},"opt":{"static":{"t":"arr","min":1,"max":4,"of":{"t":"num","abs":1000000000}}}}}}}},
    "property.keys.paste": {"command":"object.property.keys.paste","result":"command","node":{"t":"obj","req":{"frame":{"t":"num","min":0,"max":1000000000},"tracks":{"t":"arr","min":1,"max":128,"of":{"t":"obj","req":{"target":{"t":"obj","req":{"contextId":{"t":"str","min":1,"max":256},"layerUid":{"t":"str","min":1,"max":256}},"opt":{"strokeId":{"t":"str","min":1,"max":256}}},"property":{"t":"str","min":1,"max":256},"keys":{"t":"arr","min":1,"max":512,"of":{"t":"obj","req":{"dt":{"t":"num","min":0,"max":1000000000},"v":{"t":"arr","min":1,"max":4,"of":{"t":"num","abs":1000000000}}},"opt":{"hold":{"t":"bool"},"curvePoints":{"t":"arr","min":0,"max":64,"of":{"t":"obj","req":{"x":{"t":"num","abs":1000000000},"y":{"t":"num","abs":1000000000}},"opt":{"tx":{"t":"num","abs":1000000000},"ty":{"t":"num","abs":1000000000}}}}}}}}}}}}},
"property.batch": {"command":"object.property.batch","result":"command","node":{"t":"obj","req":{"edits":{"t":"arr","min":1,"max":64,"of":{"t":"obj","req":{"target":{"t":"obj","req":{"contextId":{"t":"str","min":1,"max":256},"layerUid":{"t":"str","min":1,"max":256}},"opt":{"strokeId":{"t":"str","min":1,"max":256}}},"property":{"t":"str","min":1,"max":256},"action":{"t":"union","by":"kind","cases":{"setValue":{"req":{"frame":{"t":"num","abs":1000000000},"values":{"t":"arr","min":1,"max":4,"of":{"t":"num","abs":1000000000}}}},"setKey":{"req":{"frame":{"t":"num","abs":1000000000},"values":{"t":"arr","min":1,"max":4,"of":{"t":"num","abs":1000000000}}}}}}}}}}}},
    "layer.compositing.edit": {"command":"object.layer.compositing.edit","result":"command","node":{"t":"union","by":"edit","cases":{"blend":{"req":{"layerUid":{"t":"str","min":1,"max":128},"mode":{"t":"enum","v":["normal","multiply","screen","overlay","darken","lighten","colorDodge","colorBurn","hardLight","softLight","difference","exclusion","hue","saturation","color","luminosity"]}}},"matteMode":{"req":{"layerUid":{"t":"str","min":1,"max":128},"mode":{"t":"enum","v":["alpha","alphaInverted","luma","lumaInverted"]}},"opt":{"source":{"t":"str","min":1,"max":128}}},"matteSource":{"req":{"layerUid":{"t":"str","min":1,"max":128},"source":{"t":"str","min":1,"max":128}}},"matteClear":{"req":{"layerUid":{"t":"str","min":1,"max":128}}},"matteMoreAdd":{"req":{"layerUid":{"t":"str","min":1,"max":128},"source":{"t":"str","min":1,"max":128}},"opt":{"mode":{"t":"enum","v":["alpha","alphaInverted","luma","lumaInverted"]}}},"matteMoreSet":{"req":{"layerUid":{"t":"str","min":1,"max":128},"index":{"t":"int","min":0,"max":4294967295}},"opt":{"source":{"t":"str","min":1,"max":128},"mode":{"t":"enum","v":["alpha","alphaInverted","luma","lumaInverted"]}}},"matteMoreRemove":{"req":{"layerUid":{"t":"str","min":1,"max":128},"index":{"t":"int","min":0,"max":4294967295}}},"effects":{"req":{"layerUid":{"t":"str","min":1,"max":128},"effects":{"t":"arr","min":0,"max":32,"of":{"t":"obj","req":{"type":{"t":"str","min":1,"max":256},"enabled":{"t":"bool"}},"opt":{"p1":{"t":"oneOf","cases":[{"t":"num","abs":1000000000},{"t":"null"}]},"p2":{"t":"oneOf","cases":[{"t":"num","abs":1000000000},{"t":"null"}]},"p3":{"t":"oneOf","cases":[{"t":"num","abs":1000000000},{"t":"null"}]},"p4":{"t":"oneOf","cases":[{"t":"num","abs":1000000000},{"t":"null"}]},"p5":{"t":"oneOf","cases":[{"t":"num","abs":1000000000},{"t":"null"}]},"p6":{"t":"oneOf","cases":[{"t":"num","abs":1000000000},{"t":"null"}]},"p7":{"t":"oneOf","cases":[{"t":"num","abs":1000000000},{"t":"null"}]},"p8":{"t":"oneOf","cases":[{"t":"num","abs":1000000000},{"t":"null"}]},"keys":{"t":"oneOf","cases":[{"t":"null"},{"t":"json","maxBytes":2048}]}}}}}},"effectsFromSet":{"req":{"layerUid":{"t":"str","min":1,"max":128},"source":{"t":"str","min":1,"max":128}}},"effectsFromClear":{"req":{"layerUid":{"t":"str","min":1,"max":128}}},"folderCollapsed":{"req":{"layerUid":{"t":"str","min":1,"max":128},"collapsed":{"t":"bool"}}},"blendKeySet":{"req":{"layerUid":{"t":"str","min":1,"max":128},"mode":{"t":"enum","v":["normal","multiply","screen","overlay","darken","lighten","colorDodge","colorBurn","hardLight","softLight","difference","exclusion","hue","saturation","color","luminosity"]},"index":{"t":"int","min":0,"max":4294967295}}},"blendKeyRemove":{"req":{"layerUid":{"t":"str","min":1,"max":128},"index":{"t":"int","min":0,"max":4294967295}}},"blendKeysClear":{"req":{"layerUid":{"t":"str","min":1,"max":128}},"opt":{"mode":{"t":"enum","v":["normal","multiply","screen","overlay","darken","lighten","colorDodge","colorBurn","hardLight","softLight","difference","exclusion","hue","saturation","color","luminosity"]}}},"blendKeysRemove":{"req":{"layerUid":{"t":"str","min":1,"max":128},"frames":{"t":"arr","min":1,"max":64,"of":{"t":"int","min":0,"max":4294967295}}}},"blendKeysMove":{"req":{"layerUid":{"t":"str","min":1,"max":128},"frames":{"t":"arr","min":1,"max":64,"of":{"t":"int","min":0,"max":4294967295}},"by":{"t":"int","min":-2147483648,"max":2147483647}}}}}},
    "layer.parent.set": {"command":"object.layer.parent.set","result":"command","node":{"t":"obj","req":{"contextId":{"t":"str","min":1,"max":256},"layerUid":{"t":"str","min":1,"max":128},"parentLayerUid":{"t":"oneOf","cases":[{"t":"str","min":1,"max":128},{"t":"null"}]},"frame":{"t":"int","min":0,"max":4294967295}}}},
    "layer.timeLink.set": {"command":"object.layer.timeLink.set","result":"command","node":{"t":"obj","req":{"contextId":{"t":"str","min":1,"max":256},"layerUid":{"t":"str","min":1,"max":128},"sourceLayerUid":{"t":"oneOf","cases":[{"t":"str","min":1,"max":128},{"t":"null"}]},"frame":{"t":"int","min":0,"max":4294967295}},"opt":{"mode":{"t":"enum","v":["both","in","out"]},"srcAnchor":{"t":"enum","v":["in","out"]}}}},
    "layer.followPath.set": {"command":"object.layer.followPath.set","result":"command","node":{"t":"obj","req":{"contextId":{"t":"str","min":1,"max":256},"layerUid":{"t":"str","min":1,"max":128},"targetLayerUid":{"t":"oneOf","cases":[{"t":"str","min":1,"max":128},{"t":"null"}]}},"opt":{"align":{"t":"bool"}}}},
    "layer.color.set": {"command":"object.layer.color.set","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":128},"color":{"t":"str","min":7,"max":7}},"opt":{"selected":{"t":"arr","min":0,"max":128,"of":{"t":"str","min":1,"max":128}}}}},
    "layer.kind.create": {"command":"object.layer.kind.create","result":"created","node":{"t":"obj","req":{"kind":{"t":"enum","v":["null","effect","guide","folder","effector"]},"name":{"t":"str","min":0,"max":256},"frame":{"t":"int","min":0,"max":4294967295}},"opt":{"pos":{"t":"pair","abs":1000000000},"children":{"t":"arr","min":0,"max":128,"of":{"t":"str","min":1,"max":128}},"target":{"t":"str","min":1,"max":128}}}},
    "layer.folder.reparent": {"command":"object.layer.folder.reparent","result":"command","node":{"t":"obj","req":{"layerUids":{"t":"arr","min":1,"max":128,"of":{"t":"str","min":1,"max":128}},"folderUid":{"t":"oneOf","cases":[{"t":"str","min":1,"max":128},{"t":"null"}]},"frame":{"t":"int","min":0,"max":4294967295}},"opt":{"reorder":{"t":"obj","req":{"gap":{"t":"num","abs":1000000000},"selection":{"t":"obj","req":{"active":{"t":"str","min":1,"max":128},"selected":{"t":"arr","min":0,"max":128,"of":{"t":"str","min":1,"max":128}}},"opt":{"anchor":{"t":"oneOf","cases":[{"t":"str","min":1,"max":128},{"t":"null"}]}}}}}}}},
    "layer.range.arrange": {"command":"object.layer.range.arrange","result":"command","node":{"t":"obj","req":{"contextId":{"t":"str","min":1,"max":256},"layerUids":{"t":"arr","min":1,"max":128,"of":{"t":"str","min":1,"max":128}},"action":{"t":"enum","v":["reset","alignLeft","alignCenter","alignRight","distribute","flip","stagger"]},"frame":{"t":"int","min":0,"max":4294967295}},"opt":{"step":{"t":"int","min":-1000000000,"max":1000000000}}}},
    "layer.marker.add": {"command":"object.layer.marker.add","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":128},"frame":{"t":"int","min":0,"max":4294967295}},"opt":{"name":{"t":"str","min":0,"max":1024},"contextId":{"t":"str","min":1,"max":256}}}},
    "layer.marker.edit": {"command":"object.layer.marker.edit","result":"command","node":{"t":"obj","req":{"layerUid":{"t":"str","min":1,"max":128},"frame":{"t":"int","min":0,"max":4294967295},"edit":{"t":"enum","v":["update","remove"]}},"opt":{"contextId":{"t":"str","min":1,"max":256},"occurrence":{"t":"int","min":0,"max":4095},"newFrame":{"t":"int","min":0,"max":4294967295},"name":{"t":"str","min":0,"max":1024}}}}
  };
  const has = (value, key) => Object.prototype.hasOwnProperty.call(value, key);
  const fail = (message) => { throw new TypeError(message); };
  const bytes = (text) => (typeof TextEncoder === 'function' ? new TextEncoder().encode(text).length : unescape(encodeURIComponent(text)).length);
  const plain = (v) => v !== null && typeof v === 'object' && !Array.isArray(v) && (Object.getPrototypeOf(v) === Object.prototype || Object.getPrototypeOf(v) === null);

  function number(n, v, at) {
    if (typeof v !== 'number' || !Number.isFinite(v)) fail(`${at} must be a finite number`);
    if (n.abs !== undefined && Math.abs(v) > n.abs) fail(`${at} exceeds the magnitude bound`);
    if ((n.min !== undefined && v < n.min) || (n.max !== undefined && v > n.max)) fail(`${at} is out of range`);
  }
  // Closed object: `tag` is the [member, value] pair a union case adds as a required constant member.
  function object(n, v, at, tag) {
    if (!plain(v)) fail(`${at} must be a plain object`);
    const req = n.req || {}, opt = n.opt || {}, keys = Object.keys(v);
    for (const key of keys) if (!(has(req, key) || has(opt, key) || (tag && key === tag[0]))) fail(`${at}.${key} is not declared`);
    for (const key of Object.keys(req)) if (!has(v, key)) fail(`${at}.${key} is missing`);
    if (tag && v[tag[0]] !== tag[1]) fail(`${at}.${tag[0]} is missing`);
    if (n.minMembers && keys.length < n.minMembers) fail(`${at} carries no member`);
    if (n.xor && keys.filter((key) => n.xor.includes(key)).length !== 1) fail(`${at} must name exactly one of ${n.xor.join(', ')}`);
    for (const key of keys) if (!(tag && key === tag[0])) check(has(req, key) ? req[key] : opt[key], v[key], `${at}.${key}`);
  }
  function perimeter(points) {
    let sum = 0;
    points.forEach((p, i) => { const q = points[(i + 1) % points.length]; sum += Math.hypot(q[0] - p[0], q[1] - p[1]); });
    return sum;
  }
  function check(n, v, at) {
    switch (n.t) {
      case 'obj': return object(n, v, at, null);
      case 'union': {
        if (!plain(v) || typeof v[n.by] !== 'string' || !has(n.cases, v[n.by])) fail(`${at}.${n.by} is not admitted`);
        return object(n.cases[v[n.by]], v, at, [n.by, v[n.by]]);
      }
      case 'oneOf': {
        if (!Array.isArray(n.cases)) fail(`${at} has invalid alternatives`);
        let matches = 0;
        for (const branch of n.cases) {
          try { check(branch, v, at); matches += 1; }
          catch (error) { if (!(error instanceof TypeError)) throw error; }
        }
        if (matches !== 1) fail(`${at} must match exactly one admitted shape`);
        return undefined;
      }
      case 'null':
        if (v !== null) fail(`${at} must be null`);
        return undefined;
      case 'str':
        if (typeof v !== 'string' || bytes(v) < (n.min || 0) || (n.max !== undefined && bytes(v) > n.max)) fail(`${at} is not a bounded string`);
        return undefined;
      case 'int':
        if (!Number.isSafeInteger(v) || v < n.min || v > n.max) fail(`${at} must be an integer in ${n.min}..${n.max}`);
        return undefined;
      case 'num': return number(n, v, at);
      case 'bool':
        if (typeof v !== 'boolean') fail(`${at} must be a boolean`);
        return undefined;
      case 'enum':
        if (typeof v !== 'string' || !n.v.includes(v)) fail(`${at} is not admitted`);
        return undefined;
      case 'arr': {
        if (!Array.isArray(v) || v.length < (n.min || 0) || (n.max !== undefined && v.length > n.max)) fail(`${at} has an invalid length`);
        v.forEach((item, i) => check(n.of, item, `${at}[${i}]`));
        if (n.perimeter !== undefined && perimeter(v) > n.perimeter) fail(`${at} perimeter exceeds ${n.perimeter}`);
        return undefined;
      }
      case 'json':
        if (!plain(v) || bytes(JSON.stringify(v)) > n.maxBytes) fail(`${at} must be a bounded object`);
        return undefined;
      case 'pair':
        if (!Array.isArray(v) || v.length !== 2) fail(`${at} must be a pair`);
        v.forEach((item, i) => number(n, item, `${at}[${i}]`));
        return undefined;
      default: return fail('unknown shape node');
    }
  }

  const OPERATIONS = Object.freeze(Object.keys(SPEC).map((suffix) => PREFIX + suffix));
  const spec = (operation) => (typeof operation === 'string' && operation.startsWith(PREFIX) && has(SPEC, operation.slice(PREFIX.length)) ? SPEC[operation.slice(PREFIX.length)] : null);
  const admitted = (operation) => spec(operation) !== null;

  function payload(operation, value) {
    const entry = spec(operation);
    if (!entry) fail('native object operation is not declared');
    if (!plain(value) || value.command !== entry.command) fail(`${operation} command is invalid`);
    const body = Object.assign({}, value);
    delete body.command;
    check(entry.node, body, operation);
  }
  function result(operation, value) {
    const entry = spec(operation);
    if (!entry) fail('native object operation is not declared');
    if (!plain(value) || typeof value.applied !== 'boolean') fail('invalid object edit result');
    const keys = Object.keys(value).sort().join(',');
    if (entry.result === 'created') {
      if (keys !== 'applied,historyEntriesAdded,layerUid' || value.applied !== true || value.historyEntriesAdded !== 1) fail('invalid widget creation disposition');
      if (typeof value.layerUid !== 'string' || !value.layerUid.length) fail('layerUid must be a non-empty string');
      return;
    }
    if (keys !== 'applied,historyEntriesAdded' || value.historyEntriesAdded !== (value.applied ? 1 : 0)) fail('invalid object edit disposition');
  }
  function correlate(request, response) {
    if (response.instanceId !== request.instanceId) fail('object edit response owner mismatch');
    const replaced = response.ok === false && response.error && response.error.code === 'wrong_document';
    if (response.documentId !== request.documentId && !replaced) fail('object edit response document mismatch');
    if (!response.ok) return;
    if (response.contentRevision !== request.expectedRevision + (response.result.applied ? 1 : 0)) fail('object edit receipt revision mismatch');
  }
  // Authored identities may legitimately start with data: or blob:; the SDK only inspects them as text.
  const OPAQUE = Object.freeze({ has: (at) => /^payload\./.test(at) || at === 'result.layerUid' });
  const own = Object.freeze({ admitted, requiresRevision: admitted, payload, result, correlate, paths: (operation) => (admitted(operation) ? OPAQUE : null) });

  function compose(base) {
    if (Arcs) base = Arcs.compose(base); // query.document.object.tween.arcs (native-tween-arcs-contract.js)
    if (!base) return own;
    return Object.freeze({
      admitted: (op) => admitted(op) || base.admitted(op),
      requiresRevision: (op) => admitted(op) || base.requiresRevision(op),
      payload: (op, value, envelope) => (admitted(op) ? payload(op, value) : base.payload(op, value, envelope)),
      result: (op, value) => (admitted(op) ? result(op, value) : base.result(op, value)),
      correlate: (request, response) => (admitted(request.operation) ? correlate(request, response) : base.correlate(request, response)),
      paths: (op) => (admitted(op) ? OPAQUE : base.paths(op)),
    });
  }
  const commandOf = (operation) => { const entry = spec(operation); return entry ? entry.command : null; };
  return Object.freeze({ OPERATIONS, SPEC, admitted, requiresRevision: admitted, payload, result, correlate, paths: own.paths, compose, commandOf, bytes,
    MESH_EDIT: PREFIX + 'image.mesh.edit', WIDGET_CREATE: PREFIX + 'widget.create', WIDGET_WRITE: PREFIX + 'widget.write',
    WIDGET_SETTINGS: PREFIX + 'widget.settings', RIG_EDIT: PREFIX + 'rig.edit', RIG_POSE: PREFIX + 'rig.pose',
    LABS_SPEED_LINES: PREFIX + 'labs.speedLines', LABS_BOIL: PREFIX + 'labs.boil', LABS_FOLLOW_PATH: PREFIX + 'labs.followPath',
    LABS_REFERENCE_FILL: PREFIX + 'labs.referenceFill',
    LABS_PINGPONG: PREFIX + 'labs.pingpong', LABS_RETIME: PREFIX + 'labs.retime', LABS_INTERVAL: PREFIX + 'labs.interval',
    LABS_MOVE_TO_LAYER: PREFIX + 'labs.moveToLayer',
    TWEEN_GENERATE: PREFIX + 'tween.generate', TWEEN_REGENERATE: PREFIX + 'tween.regenerate', TWEEN_SPLIT: PREFIX + 'tween.split', TWEEN_REASSIGN: PREFIX + 'tween.reassign',
    TWEEN_ARC: PREFIX + 'tween.arc',
    PRESET_APPLY: PREFIX + 'property.preset.apply', KEYS_PASTE: PREFIX + 'property.keys.paste', PROPERTY_BATCH: PREFIX + 'property.batch',
    COMPOSITING_EDIT: PREFIX + 'layer.compositing.edit',
    PARENT_SET: PREFIX + 'layer.parent.set', TIME_LINK_SET: PREFIX + 'layer.timeLink.set', FOLLOW_PATH_SET: PREFIX + 'layer.followPath.set', COLOR_SET: PREFIX + 'layer.color.set',
    KIND_CREATE: PREFIX + 'layer.kind.create', FOLDER_REPARENT: PREFIX + 'layer.folder.reparent',
    RANGE_ARRANGE: PREFIX + 'layer.range.arrange',
    MARKER_ADD: PREFIX + 'layer.marker.add', MARKER_EDIT: PREFIX + 'layer.marker.edit' });
}));
