use serde_json::{json, Value};
pub mod group1;
pub mod group2;
pub mod group3;
pub mod group4;
pub fn pass(id: &str, message: impl Into<String>, details: Value) -> Value {
    result(id, "pass", message, details)
}
pub fn warn(id: &str, message: impl Into<String>, details: Value) -> Value {
    result(id, "warn", message, details)
}
pub fn fail(id: &str, message: impl Into<String>, details: Value) -> Value {
    result(id, "fail", message, details)
}
fn result(id: &str, status: &str, message: impl Into<String>, details: Value) -> Value {
    let score = match status {
        "pass" => 100,
        "fail" => 0,
        _ => 50,
    };
    let mut r = json!({"ruleId":id,"status":status,"message":message.into(),"score":score});
    if !details.is_null() {
        r["details"] = details;
    }
    r
}
pub fn not_measured(id: &str, message: impl Into<String>, details: Value, reason: &str) -> Value {
    let mut r = result(id, "not-measured", message, details);
    r["weight"] = json!(0);
    if !reason.is_empty() {
        r["reason"] = json!(reason);
    }
    r
}
