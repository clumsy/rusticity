pub mod actions;
pub mod columns;
pub mod elastic_ips;
pub mod endpoints;
pub mod internet_gateways;
pub mod inventory;
pub(crate) mod list;
pub mod nat_gateways;
pub mod network_acls;
pub(crate) mod page;
pub mod route_tables;
pub mod security_groups;
pub mod subnets;
pub mod transit_gateways;

use crate::console::{component, ConsoleUrl};
use ratatui::style::Color;
use std::collections::HashMap;

/// A VPC, subnet, NAT gateway or VPC endpoint state as the VPC lists show
/// it.
pub(crate) fn state_label(raw: &str) -> (String, Color) {
    match raw.to_ascii_lowercase().as_str() {
        "available" => ("✅ Available".into(), Color::Green),
        "pending" => ("⏳ Pending".into(), Color::Yellow),
        "pendingacceptance" => ("⏳ Pending acceptance".into(), Color::Yellow),
        "modifying" => ("⏳ Modifying".into(), Color::Yellow),
        "deleting" => ("⏳ Deleting".into(), Color::Yellow),
        "deleted" => ("Deleted".into(), Color::White),
        "expired" => ("Expired".into(), Color::White),
        "partial" => ("Partial".into(), Color::Yellow),
        "rejected" => ("Rejected".into(), Color::Red),
        "failed" => ("Failed".into(), Color::Red),
        _ => (raw.to_string(), Color::White),
    }
}

/// An internet gateway attachment state as the VPC console shows it: the
/// API reports an attached gateway as `available`.
pub(crate) fn attachment_label(raw: &str) -> String {
    match raw.to_ascii_lowercase().as_str() {
        "available" | "attached" => "✅ Attached".into(),
        "attaching" => "⏳ Attaching".into(),
        "detaching" => "⏳ Detaching".into(),
        "detached" => "Detached".into(),
        _ => raw.to_string(),
    }
}

/// An internet gateway block mode as the VPC lists show it.
pub(crate) fn block_public_access_label(raw: &str) -> (String, Color) {
    match raw.to_ascii_lowercase().as_str() {
        "off" => ("❌ Off".into(), Color::White),
        "block-ingress" => ("✅ Block ingress".into(), Color::Green),
        "block-bidirectional" => ("✅ Block bidirectional".into(), Color::Green),
        _ => (raw.to_string(), Color::White),
    }
}

/// The VPC console page of one list, e.g. `subnets:`.
pub(crate) fn console_url_list(region: &str, fragment: &str) -> String {
    ConsoleUrl::regional(region, "/vpcconsole/home")
        .query("region", region)
        .fragment(fragment)
        .finish()
}

pub fn init(i18n: &mut HashMap<String, String>) {
    for column in columns::Column::ALL {
        i18n.entry(column.id().into())
            .or_insert_with(|| column.default_name().into());
    }
}

pub fn console_url_vpc_details(region: &str, vpc_id: &str) -> String {
    ConsoleUrl::regional(region, "/vpcconsole/home")
        .query("region", region)
        .fragment(format!("VpcDetails:VpcId={}", component(vpc_id)))
        .finish()
}

pub fn console_url(region: &str) -> String {
    console_url_list(region, "vpcs:")
}

#[cfg(test)]
mod elastic_ip_tests;
#[cfg(test)]
mod endpoint_tests;
#[cfg(test)]
mod gateway_tests;
#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod nat_gateway_tests;
#[cfg(test)]
mod network_acl_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod related_tests;
#[cfg(test)]
mod route_table_tests;
#[cfg(test)]
mod security_group_tests;
#[cfg(test)]
mod subnet_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transit_gateway_tests;
