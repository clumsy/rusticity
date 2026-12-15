//! One route table with its routes, subnet associations, edge associations,
//! route propagation and tags, as its VPC console page shows them. Three
//! read-only calls in parallel, all scoped to the VPC of the table:
//! DescribeRouteTables (the table, and every explicit association in the
//! VPC), DescribeSubnets and DescribeVpnGateways. Never a mutating call.
use super::{RouteTable, Subnet, VpcClient};
use crate::ec2::detail::Section;
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::{
    Filter, Route as SdkRoute, RouteOrigin, RouteState, RouteTable as SdkRouteTable,
    RouteTableAssociationStateCode,
};
use std::{collections::HashSet, time::Duration};

/// Bound on each of the two reads.
const TIMEOUT: Duration = Duration::from_secs(30);

/// One route of the table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Route {
    /// The IPv4 or IPv6 CIDR block, or the prefix list.
    pub destination: String,
    /// The gateway, NAT gateway, interface, peering or other target; `local`
    /// for the VPC itself.
    pub target: String,
    /// `active` or `blackhole`, as the API names it.
    pub status: String,
    /// Added by route propagation from a virtual private gateway.
    pub propagated: bool,
}

/// One subnet as the Subnet associations tab lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssociatedSubnet {
    /// The `Name` tag.
    pub name: String,
    pub subnet_id: String,
    pub ipv4_cidr: String,
    /// Every IPv6 block, comma-separated.
    pub ipv6_cidr: String,
}

/// One gateway associated with the table (an edge association).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdgeAssociation {
    pub gateway_id: String,
    pub association_id: String,
    /// As the API names it, e.g. `associated`.
    pub state: String,
}

/// One virtual private gateway as the Route propagation tab lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Propagation {
    pub gateway_id: String,
    /// The table propagates the routes of this gateway.
    pub propagating: bool,
}

/// The page of one route table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteTableDetail {
    pub table: RouteTable,
    /// In the order the API returns them.
    pub routes: Vec<Route>,
    /// Subnets this table is explicitly associated with, by subnet ID; or
    /// why the subnets of the VPC could not be read.
    pub explicit_subnets: Section<AssociatedSubnet>,
    /// Subnets of the VPC that no route table is explicitly associated with
    /// (they use the main route table), by subnet ID.
    pub implicit_subnets: Section<AssociatedSubnet>,
    pub edges: Vec<EdgeAssociation>,
    /// The virtual private gateways attached to the VPC, then any other
    /// gateway the table propagates, by gateway ID.
    pub propagation: Section<Propagation>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

/// An association that still routes traffic.
fn current(state: Option<&RouteTableAssociationStateCode>) -> bool {
    !matches!(
        state,
        Some(
            RouteTableAssociationStateCode::Disassociated | RouteTableAssociationStateCode::Failed
        )
    )
}

pub(super) fn route(route: &SdkRoute) -> Route {
    let destination = route
        .destination_cidr_block()
        .or(route.destination_ipv6_cidr_block())
        .or(route.destination_prefix_list_id())
        .unwrap_or_default()
        .to_string();
    let target = route
        .gateway_id()
        .or(route.nat_gateway_id())
        .or(route.transit_gateway_id())
        .or(route.vpc_peering_connection_id())
        .or(route.egress_only_internet_gateway_id())
        .or(route.carrier_gateway_id())
        .or(route.local_gateway_id())
        .or(route.core_network_arn())
        .or(route.network_interface_id())
        .or(route.instance_id())
        .unwrap_or_default()
        .to_string();
    Route {
        destination,
        target,
        status: route
            .state()
            .map(RouteState::as_str)
            .unwrap_or_default()
            .to_string(),
        propagated: route.origin() == Some(&RouteOrigin::EnableVgwRoutePropagation),
    }
}

pub(super) fn associated(subnet: &Subnet) -> AssociatedSubnet {
    AssociatedSubnet {
        name: subnet.name.clone(),
        subnet_id: subnet.subnet_id.clone(),
        ipv4_cidr: subnet.ipv4_cidr.clone(),
        ipv6_cidr: subnet.ipv6_cidrs.clone(),
    }
}

/// The two subnet sections of `table` from the route tables and subnets of
/// its VPC.
fn subnet_sections(
    table: &SdkRouteTable,
    vpc_tables: &[SdkRouteTable],
    subnets: &[Subnet],
) -> (Vec<AssociatedSubnet>, Vec<AssociatedSubnet>) {
    let own: HashSet<&str> = table
        .associations()
        .iter()
        .filter(|a| current(a.association_state().and_then(|s| s.state())))
        .filter_map(|a| a.subnet_id())
        .collect();
    let any: HashSet<&str> = vpc_tables
        .iter()
        .flat_map(|t| t.associations())
        .filter(|a| current(a.association_state().and_then(|s| s.state())))
        .filter_map(|a| a.subnet_id())
        .collect();
    let mut explicit: Vec<AssociatedSubnet> = subnets
        .iter()
        .filter(|s| own.contains(s.subnet_id.as_str()))
        .map(associated)
        .collect();
    let mut implicit: Vec<AssociatedSubnet> = subnets
        .iter()
        .filter(|s| !any.contains(s.subnet_id.as_str()))
        .map(associated)
        .collect();
    explicit.sort_by(|a, b| a.subnet_id.cmp(&b.subnet_id));
    implicit.sort_by(|a, b| a.subnet_id.cmp(&b.subnet_id));
    (explicit, implicit)
}

impl VpcClient {
    /// Read one route table of the VPC `vpc_id` with what its page shows. A
    /// table that is not in that VPC in this Region is an error; the subnets
    /// failing only marks the two subnet sections, the gateways failing only
    /// Route propagation.
    pub async fn route_table_details(
        &self,
        route_table_id: &str,
        vpc_id: &str,
    ) -> Result<RouteTableDetail> {
        let client = self.config.ec2_client();
        let vpc = || Filter::builder().name("vpc-id").values(vpc_id).build();
        let tables = client
            .describe_route_tables()
            .filters(vpc())
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let subnets = client
            .describe_subnets()
            .filters(vpc())
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let gateways = client
            .describe_vpn_gateways()
            .filters(
                Filter::builder()
                    .name("attachment.vpc-id")
                    .values(vpc_id)
                    .build(),
            )
            .send();
        let (tables, subnets, gateways) = tokio::join!(
            tokio::time::timeout(TIMEOUT, tables),
            tokio::time::timeout(TIMEOUT, subnets),
            crate::call::section("EC2 DescribeVpnGateways", gateways),
        );
        let tables = tables
            .map_err(|_| anyhow!("Route table read timed out after {}s", TIMEOUT.as_secs()))??;
        let sdk = tables
            .iter()
            .find(|t| t.route_table_id() == Some(route_table_id))
            .ok_or_else(|| {
                anyhow!("Route table {route_table_id} was not found in {vpc_id} in this Region")
            })?;
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let subnets: Section<Subnet> = match subnets {
            Ok(Ok(rows)) => Ok(rows
                .iter()
                .map(|s| Subnet::from_sdk(s, region, partition))
                .collect()),
            Ok(Err(error)) => Err(format!("{:#}", anyhow::Error::from(error))),
            Err(_) => Err(format!(
                "Subnets read timed out after {}s",
                TIMEOUT.as_secs()
            )),
        };
        let (explicit_subnets, implicit_subnets) = match &subnets {
            Ok(rows) => {
                let (explicit, implicit) = subnet_sections(sdk, &tables, rows);
                (Ok(explicit), Ok(implicit))
            }
            Err(error) => (Err(error.clone()), Err(error.clone())),
        };
        let tags = crate::tags::sorted(sdk.tags().iter().map(|t| (t.key(), t.value())));
        let edges = sdk
            .associations()
            .iter()
            .filter(|a| a.gateway_id().is_some())
            .map(|a| EdgeAssociation {
                gateway_id: a.gateway_id().unwrap_or_default().to_string(),
                association_id: a
                    .route_table_association_id()
                    .unwrap_or_default()
                    .to_string(),
                state: a
                    .association_state()
                    .and_then(|s| s.state())
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_default(),
            })
            .collect();
        let propagating: Vec<&str> = sdk
            .propagating_vgws()
            .iter()
            .filter_map(|v| v.gateway_id())
            .collect();
        let propagation = gateways.map(|out| {
            let mut ids: Vec<String> = out
                .vpn_gateways()
                .iter()
                .filter_map(|g| g.vpn_gateway_id())
                .map(String::from)
                .collect();
            ids.sort();
            for id in &propagating {
                if !ids.iter().any(|known| known == id) {
                    ids.push(id.to_string());
                }
            }
            ids.into_iter()
                .map(|gateway_id| Propagation {
                    propagating: propagating.contains(&gateway_id.as_str()),
                    gateway_id,
                })
                .collect()
        });
        Ok(RouteTableDetail {
            table: RouteTable::from_sdk(sdk, region, partition),
            routes: sdk.routes().iter().map(route).collect(),
            explicit_subnets,
            implicit_subnets,
            edges,
            propagation,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
