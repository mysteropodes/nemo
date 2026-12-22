//! Structural equality of stored members, shared by the vector edits (one copy): exact integers keep their precision and 10
//! equals 10.0, but 0 and -0.0 differ; every other member compares structurally, extension members included.
use crate::object_document::{ObjectPoint, ObjectRecord};
use serde_json::Value;

/// Compare mixed integer/float representations only when the float is exactly that integer.
/// The exclusive upper bounds avoid saturating casts at u64::MAX and i64::MAX.
fn same_integer_float(integer: &serde_json::Number, float: f64) -> bool {
    if let Some(n) = integer.as_u64() {
        if n == 0 {
            return float.to_bits() == 0.0_f64.to_bits();
        }
        return float >= 0.0
            && float < 18_446_744_073_709_551_616.0
            && float.fract() == 0.0
            && float as u64 == n;
    }
    integer.as_i64().is_some_and(|n| {
        float >= -9_223_372_036_854_775_808.0
            && float < 9_223_372_036_854_775_808.0
            && float.fract() == 0.0
            && float as i64 == n
    })
}

/// Exact integers retain their precision; 10 and 10.0 compare equal, but 0 and -0.0 do not.
/// Every other member compares structurally, extension members included.
pub(in crate::commands::object_fill_owner) fn same_value(before: &Value, after: &Value) -> bool {
    match (before, after) {
        (Value::Number(x), Value::Number(y)) => {
            if let (Some(x), Some(y)) = (x.as_u64(), y.as_u64()) {
                return x == y;
            }
            if let (Some(x), Some(y)) = (x.as_i64(), y.as_i64()) {
                return x == y;
            }
            match (x.as_f64(), y.as_f64()) {
                (Some(a), Some(b)) if x.is_f64() && y.is_f64() => a.to_bits() == b.to_bits(),
                (_, Some(b)) if y.is_f64() => same_integer_float(x, b),
                (Some(a), _) if x.is_f64() => same_integer_float(y, a),
                _ => false,
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_value(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, x)| y.get(key).is_some_and(|y| same_value(x, y)))
        }
        _ => before == after,
    }
}
pub(in crate::commands::object_fill_owner) fn same_record(before: &ObjectRecord, after: &ObjectRecord) -> bool {
    if moved(before, after) {
        return false;
    }
    match (serde_json::to_value(before), serde_json::to_value(after)) {
        (Ok(before), Ok(after)) => same_value(&before, &after),
        _ => false,
    }
}
/// Whether an anchor or a handle has another value. A transform moves most of them, and this is told without writing both records out
/// as JSON. Two numbers of different values are never the same member; equal ones (0 and -0.0 among them) are left to `same_value`.
fn moved(before: &ObjectRecord, after: &ObjectRecord) -> bool {
    let (before, after) = (&before.geometry.segments, &after.geometry.segments);
    let apart = |a: &ObjectPoint, b: &ObjectPoint| a.x.as_f64() != b.x.as_f64() || a.y.as_f64() != b.y.as_f64();
    before.len() != after.len()
        || before.iter().zip(after).any(|(a, b)| {
            apart(&a.point, &b.point) || apart(&a.handle_in, &b.handle_in) || apart(&a.handle_out, &b.handle_out)
        })
}
