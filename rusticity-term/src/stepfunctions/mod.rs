pub mod actions;
pub mod columns;
pub mod execution;
pub mod executions;
pub mod inventory;
pub mod machine;
use crate::console::{component, ConsoleUrl};
use std::collections::HashMap;

pub fn init(i18n: &mut HashMap<String, String>) {
    for column in columns::Column::ALL {
        i18n.entry(column.id().into())
            .or_insert_with(|| column.default_name().into());
    }
    for column in executions::Column::ALL {
        i18n.entry(column.id().into())
            .or_insert_with(|| column.default_name().into());
    }
}

/// Regional Step Functions console link. A state machine ARN deep-links to the
/// machine detail route; otherwise the regional State Machines list. The ARN is
/// a raw value encoded exactly once. Account/session-specific host prefixes are
/// never part of the resource link.
pub fn console_url(region: &str, state_machine_arn: Option<&str>) -> String {
    console_url_of(region, state_machine_arn, None)
}

/// The same, or the execution page when `execution_arn` is given.
pub fn console_url_of(
    region: &str,
    state_machine_arn: Option<&str>,
    execution_arn: Option<&str>,
) -> String {
    let url = ConsoleUrl::regional(region, "/states/home").query("region", region);
    if let Some(arn) = execution_arn.filter(|arn| !arn.is_empty()) {
        return url
            .fragment(format!("/v2/executions/details/{}", component(arn)))
            .finish();
    }
    match state_machine_arn {
        Some(arn) if !arn.is_empty() => url
            .fragment(format!("/statemachines/view/{}", component(arn)))
            .finish(),
        _ => url.fragment("/statemachines").finish(),
    }
}

#[cfg(test)]
mod tests;
