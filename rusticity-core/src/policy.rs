//! The statements of a resource-based policy document, as the console
//! tables of its statements list them. Read-only: a document is only parsed.
use serde_json::Value;

/// One statement. A list is its values joined by `, `; a principal object
/// is each key with its values, `AWS: a, b; Service: s`; a condition is
/// its compact JSON. Empty is a part the statement does not have.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Statement {
    pub sid: String,
    pub effect: String,
    pub principal: String,
    pub action: String,
    pub resource: String,
    pub condition: String,
}

/// A string as is, a list as its values joined by `, `.
fn joined(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(joined).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

/// `*` as is; an object as `AWS: a, b; Service: s`.
fn principal(value: &Value) -> String {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(kind, ids)| format!("{kind}: {}", joined(ids)))
            .collect::<Vec<_>>()
            .join("; "),
        other => joined(other),
    }
}

/// The statements of `document`, one statement or a list of them; none
/// for an empty document. Text that is not JSON is an error text.
pub fn statements(document: &str) -> Result<Vec<Statement>, String> {
    if document.trim().is_empty() {
        return Ok(Vec::new());
    }
    let policy: Value =
        serde_json::from_str(document).map_err(|e| format!("The policy is not JSON: {e}"))?;
    let list = match policy.get("Statement") {
        Some(Value::Array(list)) => list.iter().collect(),
        Some(one @ Value::Object(_)) => vec![one],
        _ => Vec::new(),
    };
    Ok(list
        .into_iter()
        .map(|s| {
            let part = |key: &str| s.get(key).map(joined).unwrap_or_default();
            Statement {
                sid: part("Sid"),
                effect: part("Effect"),
                principal: s.get("Principal").map(principal).unwrap_or_default(),
                action: part("Action"),
                resource: part("Resource"),
                condition: s
                    .get("Condition")
                    .filter(|c| !c.is_null())
                    .map(Value::to_string)
                    .unwrap_or_default(),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_statements_reads_each_part() {
        let document = r#"{"Version":"2012-10-17","Statement":[
            {"Sid":"pull","Effect":"Allow",
             "Principal":{"AWS":["arn:aws:iam::1:root","arn:aws:iam::2:root"],"Service":"s3.amazonaws.com"},
             "Action":["ecr:BatchGetImage","ecr:GetDownloadUrlForLayer"],
             "Resource":"*",
             "Condition":{"ArnLike":{"AWS:SourceArn":"arn:aws:s3:::b"}}},
            {"Effect":"Deny","Principal":"*","Action":"kinesis:*"}]}"#;
        let got = statements(document).unwrap();
        assert_eq!(
            got[0],
            Statement {
                sid: "pull".into(),
                effect: "Allow".into(),
                principal:
                    "AWS: arn:aws:iam::1:root, arn:aws:iam::2:root; Service: s3.amazonaws.com"
                        .into(),
                action: "ecr:BatchGetImage, ecr:GetDownloadUrlForLayer".into(),
                resource: "*".into(),
                condition: r#"{"ArnLike":{"AWS:SourceArn":"arn:aws:s3:::b"}}"#.into(),
            }
        );
        assert_eq!(
            got[1],
            Statement {
                effect: "Deny".into(),
                principal: "*".into(),
                action: "kinesis:*".into(),
                ..Statement::default()
            }
        );
    }

    #[test]
    fn one_statement_empty_text_and_not_json() {
        let one = statements(r#"{"Statement":{"Sid":"a","Effect":"Allow"}}"#).unwrap();
        assert_eq!((one.len(), one[0].sid.as_str()), (1, "a"));
        assert_eq!(statements("  "), Ok(Vec::new()));
        assert_eq!(statements(r#"{"Version":"2012-10-17"}"#), Ok(Vec::new()));
        assert!(statements("{not json")
            .unwrap_err()
            .starts_with("The policy is not JSON"));
    }
}
