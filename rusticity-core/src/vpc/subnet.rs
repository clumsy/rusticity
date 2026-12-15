//! One subnet with its route table, network ACL, flow logs, CIDR
//! reservations and tags, as its VPC console page shows them. Six read-only
//! calls in parallel: DescribeSubnets for the subnet and its tags,
//! DescribeRouteTables of its VPC (its explicit route table, else the main
//! one), DescribeNetworkAcls for the ACL associated with it,
//! DescribeAvailabilityZones for its network border group, DescribeFlowLogs
//! and GetSubnetCidrReservations. Never a mutating call.
use super::{
    apply_network_border_groups, apply_subnet_network_acls, apply_subnet_route_tables,
    route_table::route, FlowLog, Route, Subnet, VpcClient,
};
use crate::ec2::detail::{port_range_of, protocol, protocol_name, rule_type_of, Section};
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::{
    Filter, NetworkAcl as SdkNetworkAcl, NetworkAclEntry, RuleAction, SubnetCidrReservation,
};
use std::time::Duration;

/// Bound on each of the reads.
const TIMEOUT: Duration = Duration::from_secs(30);

/// The rule number of the default rule, which the console shows as `*`.
const DEFAULT_RULE: i32 = 32767;

/// One network ACL rule as the console tables show it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkAclRule {
    /// The number, or `*` for the default rule.
    pub rule_number: String,
    pub rule_type: String,
    pub protocol: String,
    pub port_range: String,
    /// The source of an inbound rule, the destination of an outbound one.
    pub peer: String,
    /// `Allow` or `Deny`.
    pub action: String,
}

/// One CIDR reservation of a subnet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CidrReservation {
    pub cidr: String,
    /// `prefix` or `explicit`, as the API names it.
    pub reservation_type: String,
    pub description: String,
    /// An IPv6 reservation; IPv4 otherwise.
    pub ipv6: bool,
}

impl CidrReservation {
    fn from_sdk(reservation: &SubnetCidrReservation, ipv6: bool) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            cidr: text(reservation.cidr()),
            reservation_type: text(reservation.reservation_type().map(|t| t.as_str())),
            description: text(reservation.description()),
            ipv6,
        }
    }
}

/// The page of one subnet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubnetDetail {
    /// With its route table, network ACL and network border group; one
    /// whose read failed says `Unavailable`.
    pub subnet: Subnet,
    /// The routes of its route table, or why they are unavailable.
    pub routes: Section<Route>,
    /// The rules of its network ACL, in evaluation order.
    pub inbound: Section<NetworkAclRule>,
    pub outbound: Section<NetworkAclRule>,
    pub flow_logs: Section<FlowLog>,
    /// The IPv4 reservations, then the IPv6 ones.
    pub reservations: Section<CidrReservation>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

fn rule(entry: &NetworkAclEntry) -> NetworkAclRule {
    let raw = entry.protocol().unwrap_or_default();
    let name = protocol_name(raw);
    let (from, to) = if matches!(name, "icmp" | "icmpv6") {
        let icmp = entry.icmp_type_code();
        (icmp.and_then(|c| c.r#type()), icmp.and_then(|c| c.code()))
    } else {
        let ports = entry.port_range();
        (ports.and_then(|p| p.from()), ports.and_then(|p| p.to()))
    };
    let number = entry.rule_number().unwrap_or_default();
    NetworkAclRule {
        rule_number: if number == DEFAULT_RULE {
            "*".into()
        } else {
            number.to_string()
        },
        rule_type: rule_type_of(name, from, to),
        protocol: protocol(name),
        port_range: port_range_of(name, from, to),
        peer: entry
            .cidr_block()
            .or(entry.ipv6_cidr_block())
            .unwrap_or_default()
            .to_string(),
        action: match entry.rule_action() {
            Some(RuleAction::Allow) => "Allow".into(),
            Some(RuleAction::Deny) => "Deny".into(),
            _ => String::new(),
        },
    }
}

/// The inbound and outbound rules of `acl`, each by rule number with the
/// default rule last, as the ACL evaluates them.
pub(super) fn rules(acl: &SdkNetworkAcl) -> (Vec<NetworkAclRule>, Vec<NetworkAclRule>) {
    let mut entries: Vec<&NetworkAclEntry> = acl.entries().iter().collect();
    entries.sort_by_key(|e| e.rule_number().unwrap_or_default());
    let (mut inbound, mut outbound) = (Vec::new(), Vec::new());
    for entry in entries {
        if entry.egress() == Some(true) {
            outbound.push(rule(entry));
        } else {
            inbound.push(rule(entry));
        }
    }
    (inbound, outbound)
}

fn timed_out(what: &str) -> String {
    format!("{what} read timed out after {}s", TIMEOUT.as_secs())
}

impl VpcClient {
    /// The CIDR reservations of one subnet, every page, IPv4 first.
    async fn cidr_reservations(&self, subnet_id: &str) -> Section<CidrReservation> {
        let client = self.config.ec2_client();
        let mut rows = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let read = client
                .get_subnet_cidr_reservations()
                .subnet_id(subnet_id)
                .set_next_token(token.take())
                .send();
            let page = crate::call::section("EC2 GetSubnetCidrReservations", read).await?;
            rows.extend(
                page.subnet_ipv4_cidr_reservations()
                    .iter()
                    .map(|r| CidrReservation::from_sdk(r, false)),
            );
            rows.extend(
                page.subnet_ipv6_cidr_reservations()
                    .iter()
                    .map(|r| CidrReservation::from_sdk(r, true)),
            );
            match page.next_token() {
                Some(next) if !next.is_empty() => token = Some(next.to_string()),
                _ => break,
            }
        }
        rows.sort_by_key(|r| r.ipv6);
        Ok(rows)
    }

    /// Read one subnet of the VPC `vpc_id` with what its page shows. A
    /// subnet that is not in this Region is an error; the route table, ACL,
    /// zone, flow log or CIDR reservation read failing only marks what it
    /// fills.
    pub async fn subnet_details(&self, subnet_id: &str, vpc_id: &str) -> Result<SubnetDetail> {
        let client = self.config.ec2_client();
        let filter = |name: &str, value: &str| Filter::builder().name(name).values(value).build();
        let subnets = client.describe_subnets().subnet_ids(subnet_id).send();
        let tables = client
            .describe_route_tables()
            .filters(filter("vpc-id", vpc_id))
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let acls = client
            .describe_network_acls()
            .filters(filter("association.subnet-id", subnet_id))
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let zones = client.describe_availability_zones().send();
        let (subnets, tables, acls, zones, flow_logs, reservations) = tokio::join!(
            tokio::time::timeout(TIMEOUT, subnets),
            tokio::time::timeout(TIMEOUT, tables),
            tokio::time::timeout(TIMEOUT, acls),
            tokio::time::timeout(TIMEOUT, zones),
            self.flow_logs(subnet_id),
            self.cidr_reservations(subnet_id),
        );
        let described = subnets
            .map_err(|_| anyhow!("Subnet read timed out after {}s", TIMEOUT.as_secs()))??;
        let sdk = described
            .subnets()
            .iter()
            .find(|s| s.subnet_id() == Some(subnet_id))
            .ok_or_else(|| anyhow!("Subnet {subnet_id} was not found in this Region"))?;
        let mut subnet = [Subnet::from_sdk(
            sdk,
            &self.config.region,
            crate::arn::partition(&self.config),
        )];

        let routes = match tables {
            Ok(Ok(tables)) => {
                apply_subnet_route_tables(&mut subnet, &tables);
                let id = subnet[0].route_table.clone();
                Ok(tables
                    .iter()
                    .find(|t| t.route_table_id() == Some(id.as_str()))
                    .map(|t| t.routes().iter().map(route).collect())
                    .unwrap_or_default())
            }
            Ok(Err(error)) => {
                subnet[0].route_table = "Unavailable".into();
                Err(format!("{:#}", anyhow::Error::from(error)))
            }
            Err(_) => {
                subnet[0].route_table = "Unavailable".into();
                Err(timed_out("Route table"))
            }
        };
        let (inbound, outbound) = match acls {
            Ok(Ok(acls)) => {
                apply_subnet_network_acls(&mut subnet, &acls);
                let id = subnet[0].network_acl.clone();
                let (inbound, outbound) = acls
                    .iter()
                    .find(|a| a.network_acl_id() == Some(id.as_str()))
                    .map(rules)
                    .unwrap_or_default();
                (Ok(inbound), Ok(outbound))
            }
            failed => {
                subnet[0].network_acl = "Unavailable".into();
                let error = match failed {
                    Ok(Err(error)) => format!("{:#}", anyhow::Error::from(error)),
                    _ => timed_out("Network ACL"),
                };
                (Err(error.clone()), Err(error))
            }
        };
        if let Ok(Ok(zones)) = zones {
            apply_network_border_groups(&mut subnet, zones.availability_zones());
        }
        let tags = crate::tags::sorted(sdk.tags().iter().map(|t| (t.key(), t.value())));
        let [subnet] = subnet;
        Ok(SubnetDetail {
            subnet,
            routes,
            inbound,
            outbound,
            flow_logs,
            reservations,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
