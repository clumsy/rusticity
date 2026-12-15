//! The Amazon States Language definition of a state machine, read as text:
//! pretty printed in the order the author wrote it, and its states listed.
//! Nothing is run or sent anywhere.
use crate::config::AwsConfig;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;

/// A JSON value that keeps the order of its object members, which
/// `serde_json::Value` does not without a workspace-wide feature.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Any;
        impl<'de> Visitor<'de> for Any {
            type Value = Json;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_unit<E>(self) -> Result<Json, E> {
                Ok(Json::Null)
            }
            fn visit_bool<E>(self, v: bool) -> Result<Json, E> {
                Ok(Json::Bool(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Json, E> {
                Ok(Json::Number(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Json, E> {
                Ok(Json::Number(v.into()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Json, E> {
                Ok(serde_json::Number::from_f64(v).map_or(Json::Null, Json::Number))
            }
            fn visit_str<E>(self, v: &str) -> Result<Json, E> {
                Ok(Json::String(v.into()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Json::Array(items))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
                let mut members = Vec::new();
                while let Some(member) = map.next_entry()? {
                    members.push(member);
                }
                Ok(Json::Object(members))
            }
        }
        deserializer.deserialize_any(Any)
    }
}

impl Json {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }

    fn write(&self, out: &mut String, depth: usize) {
        let pad = |out: &mut String, depth: usize| {
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
        };
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(&b.to_string()),
            Json::Number(n) => out.push_str(&n.to_string()),
            Json::String(s) => out.push_str(&serde_json::to_string(s).unwrap_or_default()),
            Json::Array(items) if items.is_empty() => out.push_str("[]"),
            Json::Object(members) if members.is_empty() => out.push_str("{}"),
            Json::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    out.push_str(if i == 0 { "" } else { "," });
                    pad(out, depth + 1);
                    item.write(out, depth + 1);
                }
                pad(out, depth);
                out.push(']');
            }
            Json::Object(members) => {
                out.push('{');
                for (i, (key, value)) in members.iter().enumerate() {
                    out.push_str(if i == 0 { "" } else { "," });
                    pad(out, depth + 1);
                    out.push_str(&serde_json::to_string(key).unwrap_or_default());
                    out.push_str(": ");
                    value.write(out, depth + 1);
                }
                pad(out, depth);
                out.push('}');
            }
        }
    }
}

/// `text` as JSON, two spaces to a level, members in the order written.
/// Text that is not JSON comes back as it is.
pub fn pretty(text: &str) -> String {
    match Json::parse(text) {
        Some(json) => {
            let mut out = String::new();
            json.write(&mut out, 0);
            out
        }
        None => text.to_string(),
    }
}

/// One state of a definition, as the States table lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateRow {
    /// Where the state stands in the definition, from 0.
    pub position: usize,
    /// The state's name; one inside a Parallel branch or a Map is prefixed
    /// with its parents: `Fan out / Charge`.
    pub name: String,
    /// `Task`, `Choice`, `Map`...
    pub kind: String,
    /// The task's resource, or the SDK integration it calls.
    pub resource: String,
    /// The state it goes to next, `End` when it ends the machine, or the
    /// branches of a Choice.
    pub next: String,
}

/// Every state of `text`, in the order written, the states inside Parallel
/// branches and Map iterations after their parent. Empty for text that is
/// not a definition.
pub fn states(text: &str) -> Vec<StateRow> {
    let mut rows = Vec::new();
    if let Some(json) = Json::parse(text) {
        collect(&json, "", &mut rows);
    }
    rows
}

fn collect(machine: &Json, prefix: &str, rows: &mut Vec<StateRow>) {
    let Some(Json::Object(states)) = machine.get("States") else {
        return;
    };
    for (name, state) in states {
        let full = format!("{prefix}{name}");
        let field = |key: &str| state.get(key).and_then(Json::str).unwrap_or_default();
        let kind = field("Type");
        let next = if kind == "Choice" {
            choice_targets(state)
        } else if matches!(state.get("End"), Some(Json::Bool(true)))
            || kind == "Succeed"
            || kind == "Fail"
        {
            "End".into()
        } else {
            field("Next").into()
        };
        rows.push(StateRow {
            position: rows.len(),
            name: full.clone(),
            kind: kind.into(),
            resource: field("Resource").into(),
            next,
        });
        let inner_prefix = format!("{full} / ");
        if let Some(Json::Array(branches)) = state.get("Branches") {
            for branch in branches {
                collect(branch, &inner_prefix, rows);
            }
        }
        for key in ["ItemProcessor", "Iterator"] {
            if let Some(inner) = state.get(key) {
                collect(inner, &inner_prefix, rows);
            }
        }
    }
}

/// `A, B, Default C`: where the rules of a Choice lead.
fn choice_targets(state: &Json) -> String {
    let mut targets: Vec<String> = Vec::new();
    if let Some(Json::Array(rules)) = state.get("Choices") {
        for rule in rules {
            if let Some(next) = rule.get("Next").and_then(Json::str) {
                if !targets.iter().any(|t| t == next) {
                    targets.push(next.into());
                }
            }
        }
    }
    if let Some(default) = state.get("Default").and_then(Json::str) {
        targets.push(format!("Default {default}"));
    }
    targets.join(", ")
}

/// The ARNs of what the tasks of `text` call: Lambda functions, SNS topics,
/// SQS queues, DynamoDB tables, ECS clusters, Glue jobs, nested state
/// machines, EventBridge buses and S3 buckets, in the order the definition
/// names them and once each. A task goes by its `Resource` ARN or by the
/// service integration it names (`arn:aws:states:::lambda:invoke`) and the
/// parameter that says what it calls; a value computed at run time (a
/// `Key.$` parameter or a JSONata expression) names nothing.
pub fn call_targets(config: &AwsConfig, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(json) = Json::parse(text) {
        walk(config, &json, &mut found);
    }
    let mut seen = std::collections::HashSet::new();
    found.retain(|arn| !arn.is_empty() && seen.insert(arn.clone()));
    found
}

fn walk(config: &AwsConfig, json: &Json, found: &mut Vec<String>) {
    match json {
        Json::Object(members) => {
            if let Some(resource) = json.get("Resource").and_then(Json::str) {
                let params = json.get("Parameters").or_else(|| json.get("Arguments"));
                found.extend(task_target(config, resource, params));
            }
            for (_, value) in members {
                walk(config, value, found);
            }
        }
        Json::Array(items) => items.iter().for_each(|item| walk(config, item, found)),
        _ => {}
    }
}

/// What one `Resource` calls: its own ARN when it is not a service
/// integration, else what the integration's parameters name.
fn task_target(config: &AwsConfig, resource: &str, params: Option<&Json>) -> Vec<String> {
    let Some(integration) = resource
        .strip_prefix("arn:")
        .and_then(|rest| rest.split_once(":states:::"))
        .map(|(_, integration)| integration)
    else {
        return resource
            .starts_with("arn:")
            .then(|| resource.to_string())
            .into_iter()
            .collect();
    };
    let Some(params) = params else {
        return Vec::new();
    };
    let service = integration.strip_prefix("aws-sdk:").unwrap_or(integration);
    let service = service.split(':').next().unwrap_or_default();
    integration_targets(config, service, params)
}

/// The ARNs of what a call of `service` with `params` names. Also reads the
/// `Parameters` a history event of a task records, see `execution`.
pub(crate) fn integration_targets(config: &AwsConfig, service: &str, params: &Json) -> Vec<String> {
    let text = |key: &str| {
        params
            .get(key)
            .and_then(Json::str)
            .filter(|v| !v.starts_with("{%"))
    };
    let regional =
        |service: &str, resource: String| crate::arn::regional(config, service, &resource);
    match service {
        "lambda" => text("FunctionName")
            .map(|f| lambda_arn(config, f))
            .into_iter()
            .collect(),
        "sns" => text("TopicArn").map(String::from).into_iter().collect(),
        "sqs" => text("QueueUrl")
            .map(|u| queue_arn(config, u))
            .into_iter()
            .collect(),
        "dynamodb" => text("TableName")
            .map(|t| {
                if t.starts_with("arn:") {
                    t.to_string()
                } else {
                    regional("dynamodb", format!("table/{t}"))
                }
            })
            .into_iter()
            .collect(),
        "ecs" => text("Cluster")
            .map(|c| {
                if c.starts_with("arn:") {
                    c.to_string()
                } else {
                    regional("ecs", format!("cluster/{c}"))
                }
            })
            .into_iter()
            .collect(),
        "glue" => text("JobName")
            .map(|j| regional("glue", format!("job/{j}")))
            .into_iter()
            .collect(),
        "states" => text("StateMachineArn")
            .map(String::from)
            .into_iter()
            .collect(),
        "s3" => text("Bucket")
            .map(|b| crate::arn::bucket(config, b))
            .into_iter()
            .collect(),
        "events" => match params.get("Entries") {
            Some(Json::Array(entries)) => entries
                .iter()
                .filter_map(|e| e.get("EventBusName").and_then(Json::str))
                .filter(|bus| !bus.starts_with("{%"))
                .map(|bus| {
                    if bus.starts_with("arn:") {
                        bus.to_string()
                    } else {
                        regional("events", format!("event-bus/{bus}"))
                    }
                })
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// A function named by its name, `name:alias`, partial ARN or full ARN.
fn lambda_arn(config: &AwsConfig, function: &str) -> String {
    if function.starts_with("arn:") {
        return function.to_string();
    }
    let name = match function.split_once(":function:") {
        Some((_, rest)) => rest,
        None => function,
    };
    let name = name.split(':').next().unwrap_or_default();
    crate::arn::regional(config, "lambda", &format!("function:{name}"))
}

/// `https://sqs.<region>.amazonaws.com/<account>/<name>` as the queue ARN.
fn queue_arn(config: &AwsConfig, url: &str) -> String {
    let path = url.split_once("://").map_or(url, |(_, rest)| rest);
    let mut parts = path.split('/');
    let (host, account, name) = (parts.next(), parts.next(), parts.next());
    match (host, account, name) {
        (Some(host), Some(account), Some(name)) if !name.is_empty() => {
            let region = host.split('.').nth(1).unwrap_or(&config.region);
            format!(
                "arn:{}:sqs:{region}:{account}:{name}",
                crate::arn::partition(config)
            )
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests;
