//! Schema-derived request shapes, compiled once per used operation. No document
//! admission, execution availability, or authoritative native semantics live here.
use crate::contract::NativeApplicationRequest;
use jsonschema::{Keyword, Registry, Resource, ValidationError, Validator};
use serde_json::{json, Map, Value};
use std::{collections::HashMap, sync::OnceLock};

include!(concat!(env!("OUT_DIR"), "/native_request_resources.rs"));

struct Operation {
    branch: usize,
    revision: Option<bool>,
    payload: OnceLock<Result<Validator, String>>,
    envelope: OnceLock<Result<Validator, String>>,
}
struct Catalog {
    schema: Value,
    resources: Registry<'static>,
    operations: HashMap<String, Operation>,
}

fn build_catalog() -> Result<Catalog, String> {
    let schema: Value = serde_json::from_str(include_str!(
        "../../engineering/application/native-transport-v2.schema.json"
    ))
    .map_err(|e| e.to_string())?;
    build_catalog_from(schema, RESOURCES)
}

fn build_catalog_from(schema: Value, sources: &[(&str, &str)]) -> Result<Catalog, String> {
    let id = schema["$id"].as_str().ok_or("missing transport id")?;
    let base = id.rsplit_once('/').ok_or("invalid transport id")?.0;
    let mut resources = Registry::new();
    for (file, source) in sources {
        let document: Value = serde_json::from_str(source).map_err(|e| format!("{file}: {e}"))?;
        resources = resources
            .add(format!("{base}/{file}"), Resource::from_contents(document))
            .map_err(|e| format!("{file}: {e}"))?;
    }
    resources = resources
        .add(id.to_owned(), Resource::from_contents(schema.clone()))
        .map_err(|e| e.to_string())?;
    let mut operations = HashMap::new();
    for (index, branch) in schema["$defs"]["Request"]["oneOf"]
        .as_array()
        .ok_or("missing request union")?
        .iter()
        .enumerate()
    {
        // The assembler checks this representation before publication. Runtime
        // still fails closed on bad embedded input instead of panicking on traffic.
        let parts = branch["allOf"].as_array().ok_or("missing request allOf")?;
        if parts.len() != 2 {
            return Err("unsupported request branch".into());
        }
        let shape = parts[1].as_object().ok_or("missing request shape")?;
        let properties = shape
            .get("properties")
            .and_then(Value::as_object)
            .ok_or("missing request properties")?;
        if shape.len() != 1
            || properties.len() != 2
            || !properties.contains_key("payload")
            || !properties.contains_key("operation")
        {
            return Err("unsupported request property projection".into());
        }
        let base = parts[0]["$ref"]
            .as_str()
            .ok_or("missing request envelope ref")?;
        if !base.starts_with("#/$defs/") {
            return Err("nonlocal request envelope".into());
        }
        // The declared envelope branch is the single source of the revision policy:
        // `RequiredRevisionRequest` requires it, `ForbiddenRevisionRequest` forbids it.
        let revision = if base.ends_with("/RequiredRevisionRequest") {
            Some(true)
        } else if base.ends_with("/ForbiddenRevisionRequest") {
            Some(false)
        } else {
            None
        };
        let op = &properties["operation"];
        let names: Vec<_> = match op.get("const") {
            Some(name) => vec![name],
            None => op["enum"]
                .as_array()
                .ok_or("missing operation const/enum")?
                .iter()
                .collect(),
        };
        for name in names {
            let name = name.as_str().ok_or("non-string operation")?.to_owned();
            if operations
                .insert(
                    name,
                    Operation {
                        branch: index,
                        revision,
                        payload: OnceLock::new(),
                        envelope: OnceLock::new(),
                    },
                )
                .is_some()
            {
                return Err("duplicate operation".into());
            }
        }
    }
    Ok(Catalog {
        schema,
        resources: resources.prepare().map_err(|e| e.to_string())?,
        operations,
    })
}

fn catalog() -> Result<&'static Catalog, &'static String> {
    static CATALOG: OnceLock<Result<Catalog, String>> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            build_catalog()
                .inspect_err(|error| tracing::error!(%error, "native request schema unavailable"))
        })
        .as_ref()
}

fn validator(operation: &str, envelope: bool) -> Result<Option<&'static Validator>, &'static str> {
    let catalog = catalog().map_err(String::as_str)?;
    let Some(entry) = catalog.operations.get(operation) else {
        return Ok(None);
    };
    let cell = if envelope {
        &entry.envelope
    } else {
        &entry.payload
    };
    cell.get_or_init(|| {
        compile(catalog, entry, envelope).inspect_err(
            |error| tracing::error!(%operation, %error, "native request validator unavailable"),
        )
    })
    .as_ref()
    .map(Some)
    .map_err(String::as_str)
}

/// Payload `type` keyword with one literal integer rule for every operation. Draft 2020-12 calls
/// any number with a zero fraction an integer, so the stock keyword admits `3.0` and `3e0`. Under
/// `"type": "integer"` a number is accepted here only when serde_json parsed it as an integer
/// (`is_i64() || is_u64()`), never when it is stored as `f64`. Most hand validators already read
/// integers with `as_u64`/`as_i64` and refused both spellings; the table validator `int_ok`
/// (`native_object_rig_contract.rs`: rig, image-mesh, labs) accepted any zero-fraction number, so
/// for those operations this rule is a deliberate tightening (`times: 3.0` is now refused).
/// `"number"` still admits every number and bounds stay with `minimum`/`maximum`. Integer
/// `const`/`enum` without a sibling `type` keep stock numeric equality (`1.0` matches `1`).
struct LiteralType(Vec<String>);

impl LiteralType {
    const NAMES: [&'static str; 7] = ["array", "boolean", "integer", "null", "number", "object", "string"];

    fn compile<'a>(
        _: &'a Map<String, Value>,
        value: &'a Value,
        _: jsonschema::paths::Location,
    ) -> Result<Box<dyn for<'i> Keyword<'i>>, ValidationError<'a>> {
        let names: Option<Vec<String>> = match value {
            Value::String(name) => Some(vec![name.clone()]),
            Value::Array(names) => names.iter().map(|name| name.as_str().map(str::to_owned)).collect(),
            _ => None,
        };
        match names.filter(|names| names.iter().all(|name| Self::NAMES.contains(&name.as_str()))) {
            Some(names) => Ok(Box::new(Self(names))),
            None => Err(ValidationError::custom("unsupported type keyword")),
        }
    }
}

impl<'i> Keyword<'i> for LiteralType {
    fn validate(&self, instance: &'i Value) -> Result<(), ValidationError<'i>> {
        if self.is_valid(instance) {
            Ok(())
        } else {
            Err(ValidationError::custom(format!("value is not of type {}", self.0.join("|"))))
        }
    }

    fn is_valid(&self, instance: &'i Value) -> bool {
        self.0.iter().any(|name| match (name.as_str(), instance) {
            ("integer", Value::Number(number)) => number.is_i64() || number.is_u64(),
            ("number", Value::Number(_))
            | ("array", Value::Array(_))
            | ("boolean", Value::Bool(_))
            | ("null", Value::Null)
            | ("object", Value::Object(_))
            | ("string", Value::String(_)) => true,
            _ => false,
        })
    }
}

fn compile(catalog: &Catalog, entry: &Operation, envelope: bool) -> Result<Validator, String> {
    let id = catalog.schema["$id"]
        .as_str()
        .ok_or("missing transport id")?;
    let branch = &catalog.schema["$defs"]["Request"]["oneOf"][entry.branch];
    let schema = if envelope {
        let base = branch["allOf"][0]["$ref"]
            .as_str()
            .ok_or("missing envelope ref")?;
        json!({"allOf":[{"$ref":format!("{id}{base}")},
                {"properties":{"operation":branch["allOf"][1]["properties"]["operation"]}}]})
    } else {
        json!({"$ref":format!("{id}#/$defs/Request/oneOf/{}/allOf/1/properties/payload", entry.branch)})
    };
    // All entries resolve into one shared registry, not cloned full trees.
    let options = jsonschema::draft202012::options().with_registry(&catalog.resources);
    // The envelope is rebuilt from typed fields, so only client payload bytes need the rule.
    let options = if envelope { options } else { options.with_keyword("type", LiteralType::compile) };
    options
        .build(&schema)
        .map_err(|e| e.to_string())
}

pub(super) fn payload(operation: &str, payload: &Value) -> Option<bool> {
    match validator(operation, false) {
        Ok(validator) => validator.map(|validator| validator.is_valid(payload)),
        Err(_) => Some(false),
    }
}

pub(crate) fn envelope(request: &NativeApplicationRequest) -> Option<bool> {
    let validator = match validator(&request.operation, true) {
        Ok(Some(validator)) => validator,
        Ok(None) => return None,
        Err(_) => return Some(false),
    };
    // Payload is checked separately at its existing diagnostic boundary. The
    // assembler forbids cross-payload conditions in projected envelope branches.
    // Avoid copying/revalidating large media payloads to check metadata.
    let mut value = json!({"apiVersion":request.api_version,"requestId":request.request_id,
        "instanceId":request.instance_id,"documentId":request.document_id,
        "operation":request.operation,"payload":{},"cancelledBeforeDispatch":request.cancelled_before_dispatch});
    if let Some(revision) = request.expected_revision {
        value["expectedRevision"] = json!(revision);
    }
    Some(validator.is_valid(&value))
}

/// Whether the operation's declared transport branch requires (`Some(true)`) or
/// forbids (`Some(false)`) `expectedRevision`; `None` for an undeclared operation.
pub(crate) fn expected_revision_policy(operation: &str) -> Option<bool> {
    catalog().ok()?.operations.get(operation)?.revision
}

/// A standalone copy of one operation's payload schema for discovery: the branch's
/// payload node with every local `$defs` entry it reaches inlined beside it, and any
/// sibling schema document it references under `referencedSchemas`.
pub(crate) fn standalone_payload_schema(operation: &str) -> Option<Value> {
    fn refs(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => map.iter().for_each(|(key, item)| match item.as_str() {
                Some(target) if key == "$ref" => out.push(target.to_owned()),
                _ => refs(item, out),
            }),
            Value::Array(items) => items.iter().for_each(|item| refs(item, out)),
            _ => {}
        }
    }
    let catalog = catalog().ok()?;
    let entry = catalog.operations.get(operation)?;
    let branch = &catalog.schema["$defs"]["Request"]["oneOf"][entry.branch];
    let mut root = branch["allOf"][1]["properties"]["payload"].clone();
    let (mut defs, mut external) = (serde_json::Map::new(), serde_json::Map::new());
    let mut pending = Vec::new();
    refs(&root, &mut pending);
    while let Some(target) = pending.pop() {
        let (file, fragment) = target.split_once('#').unwrap_or((&target, ""));
        let name = fragment.strip_prefix("/$defs/").and_then(|rest| rest.split('/').next());
        if file.is_empty() {
            let Some((name, node)) = name.and_then(|n| catalog.schema["$defs"].get(n).map(|v| (n, v)))
            else {
                continue;
            };
            if defs.insert(name.to_owned(), node.clone()).is_none() {
                refs(node, &mut pending);
            }
        } else if let Some((file, source)) = RESOURCES
            .iter()
            .find(|(name, _)| *name == file.trim_start_matches("./"))
        {
            if let Ok(document) = serde_json::from_str::<Value>(source) {
                external.insert((*file).to_owned(), document);
            }
        }
    }
    let object = root.as_object_mut()?;
    if !defs.is_empty() {
        object.insert("$defs".into(), Value::Object(defs));
    }
    if !external.is_empty() {
        object.insert("referencedSchemas".into(), Value::Object(external));
    }
    Some(root)
}

#[cfg(test)]
pub(super) fn declares(operation: &str) -> bool {
    catalog().is_ok_and(|c| c.operations.contains_key(operation))
}

#[cfg(test)]
#[path = "native_request_schema_tests.rs"]
mod tests;
