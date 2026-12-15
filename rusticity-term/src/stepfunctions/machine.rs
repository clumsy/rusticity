//! The page of an entered state machine: the Details pane from
//! `DescribeStateMachine`, and the tabs below it. The row of the list gives
//! the name, ARN and type at once; every other field comes only from the
//! fresh read, as in the other pages (see `crate::hyperpod`).
use crate::{
    async_read::ReadStatus,
    elb::view::fresh,
    spec_table::value,
    ui::{flag, palette::Palette, words},
};
use ratatui::style::Color;
use rusticity_core::{StateMachineDetail, StateMachineMetadata};

/// A state machine that can run is green; one being removed is yellow.
const STATES: Palette = Palette {
    good: &["Active"],
    busy: &["Deleting"],
    bad: &[],
};

/// The color of a Details value: states, then Enabled and Disabled.
pub(crate) fn color(_label: &str, text: &str) -> Option<Color> {
    STATES.color(text).or_else(|| match text {
        "Enabled" | "Disabled" => Some(flag::color(text)),
        _ => None,
    })
}

/// The Details pane, in console order.
pub(crate) fn fields(
    source: &StateMachineMetadata,
    detail: Option<&StateMachineDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    let f = |read: fn(&StateMachineDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("ARN", value(&source.arn)),
        ("Status", f(|d| words::sentence(&d.status))),
        ("Type", value(&words::sentence(&source.machine_type))),
        ("IAM role ARN", f(|d| d.role_arn.clone())),
        ("Description", f(|d| d.description.clone())),
        ("Creation date", f(|d| d.creation_date.clone())),
        ("X-Ray tracing", f(|d| flag::enabled(d.tracing))),
        ("Log level", f(|d| words::sentence(&d.log_level))),
        (
            "Include execution data",
            f(|d| flag::enabled(d.include_execution_data)),
        ),
        ("Log destination", f(|d| d.log_groups.join(", "))),
        ("Encryption", f(encryption)),
        ("Revision ID", f(|d| d.revision_id.clone())),
    ]
}

/// The AWS owned key, or the customer managed KMS key by its ARN.
fn encryption(d: &StateMachineDetail) -> String {
    let kind = match d.encryption_type.as_str() {
        "AWS_OWNED_KEY" => "AWS owned key".into(),
        "CUSTOMER_MANAGED_KMS_KEY" => "Customer managed key".into(),
        other => words::sentence(other),
    };
    match (kind.as_str(), d.kms_key.as_str()) {
        ("", key) => key.into(),
        (kind, "") => kind.into(),
        (kind, key) => format!("{kind} ({key})"),
    }
}

#[cfg(test)]
mod tests;
