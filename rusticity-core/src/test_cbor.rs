//! Tests: replies of an RPC v2 CBOR service, written as JSON and encoded
//! to CBOR, a `{"$ts": seconds}` object standing for a timestamp.
use aws_smithy_cbor::Encoder;
use serde_json::{json, Value};

fn encode(value: &Value, out: &mut Encoder) {
    match value {
        Value::Object(map) if map.contains_key("$ts") => {
            let secs = map["$ts"].as_i64().unwrap();
            out.timestamp(&aws_smithy_types::DateTime::from_secs(secs));
        }
        Value::Object(map) => {
            out.map(map.len());
            for (key, value) in map {
                out.str(key);
                encode(value, out);
            }
        }
        Value::Array(items) => {
            out.array(items.len());
            for item in items {
                encode(item, out);
            }
        }
        Value::String(text) => {
            out.str(text);
        }
        Value::Bool(flag) => {
            out.boolean(*flag);
        }
        Value::Number(n) => match n.as_i64() {
            Some(whole) => {
                out.integer(whole as i32);
            }
            None => {
                out.double(n.as_f64().unwrap());
            }
        },
        Value::Null => {
            out.null();
        }
    }
}

pub(crate) fn cbor(value: Value) -> Vec<u8> {
    let mut out = Encoder::new(Vec::new());
    encode(&value, &mut out);
    out.into_writer()
}

/// A timestamp of `secs` seconds since the epoch.
pub(crate) fn ts(secs: i64) -> Value {
    json!({ "$ts": secs })
}
