//! Related resources of the VPC lists, each from scoped, read-only describe
//! calls: what a VPC holds (one filtered describe per kind, as its resource
//! map shows it), and what one subnet, route table, network ACL, security
//! group, internet gateway, endpoint, Elastic IP or NAT gateway names
//! explicitly. Never a mutating call or an account-wide crawl.
use super::{arn_str, push};
use crate::config::AwsConfig;
use crate::finder::{Resource, ResourceKind, SearchUpdate, RESULT_LIMIT};
use anyhow::Result;
use aws_sdk_ec2::types::{Filter, NatGatewayState, Tag};
use tokio::sync::mpsc;

/// The reads of a VPC, one per kind it holds.
pub(super) const VPC_PARTS: usize = 7;

/// The EC2 resource an ID names, by its prefix; None for a `local` route
/// target and for IDs of kinds this does not know.
pub(super) fn ec2_id(config: &AwsConfig, id: &str) -> Option<Resource> {
    // Two-part prefixes first: `tgw-rtb-…` is no transit gateway.
    let prefix = ["tgw-rtb", "tgw-attach"]
        .into_iter()
        .find(|p| id.strip_prefix(p).is_some_and(|rest| rest.starts_with('-')))
        .or_else(|| id.split_once('-').map(|(prefix, _)| prefix))?;
    let resource_type = match prefix {
        "tgw-rtb" => "transit-gateway-route-table",
        "tgw-attach" => "transit-gateway-attachment",
        "vpn" => "vpn-connection",
        "vpc" => "vpc",
        "subnet" => "subnet",
        "sg" => "security-group",
        "rtb" => "route-table",
        "acl" => "network-acl",
        "igw" => "internet-gateway",
        "vpce" => "vpc-endpoint",
        "eipalloc" => "elastic-ip",
        "nat" => "natgateway",
        "eni" => "network-interface",
        "i" => "instance",
        "pcx" => "vpc-peering-connection",
        "tgw" => "transit-gateway",
        "eigw" => "egress-only-internet-gateway",
        "vgw" => "vpn-gateway",
        "cagw" => "carrier-gateway",
        "lgw" => "local-gateway",
        _ => return None,
    };
    Resource::from_arn(&arn_str(
        config,
        "ec2",
        &config.region,
        &format!("{resource_type}/{id}"),
    ))
}

/// `resource` named by the Name tag of what was described, when it has one.
fn named(resource: Option<Resource>, tags: &[Tag]) -> Option<Resource> {
    let mut resource = resource?;
    if let Some(name) = tags
        .iter()
        .find(|t| t.key() == Some("Name"))
        .and_then(Tag::value)
        .filter(|v| !v.is_empty())
    {
        resource.name = name.to_string();
    }
    Some(resource)
}

/// Push the resource each item of a paginated describe names, if any, up to
/// `RESULT_LIMIT` items; true when it stopped there.
macro_rules! each {
    ($tx:expr, $request:expr, |$item:ident| $found:expr) => {{
        let mut items = $request.into_paginator().items().send();
        let mut count = 0;
        let mut limited = false;
        while let Some($item) = items.next().await {
            let $item = $item?;
            let found: Option<Resource> = $found;
            if let Some(resource) = found {
                push($tx, resource).await;
            }
            count += 1;
            if count >= RESULT_LIMIT {
                let _ = $tx
                    .send(SearchUpdate::Warning(format!(
                        "Pagination capped at {RESULT_LIMIT} results (may be incomplete)"
                    )))
                    .await;
                limited = true;
                break;
            }
        }
        limited
    }};
}

/// Part `part` of what the VPC holds: its subnets, route tables, network
/// ACLs, security groups, internet gateways, NAT gateways or endpoints.
pub(super) async fn vpc_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
    part: usize,
) -> Result<bool> {
    let client = config.ec2_client();
    let (config, tx) = (&config, &tx);
    let of_vpc = |name: &str| Filter::builder().name(name).values(&source.id).build();
    let id = |id: Option<&str>| ec2_id(config, id.unwrap_or_default());
    Ok(match part {
        0 => each!(
            tx,
            client.describe_subnets().filters(of_vpc("vpc-id")),
            |s| named(id(s.subnet_id()), s.tags())
        ),
        1 => each!(
            tx,
            client.describe_route_tables().filters(of_vpc("vpc-id")),
            |t| named(id(t.route_table_id()), t.tags())
        ),
        2 => each!(
            tx,
            client.describe_network_acls().filters(of_vpc("vpc-id")),
            |a| named(id(a.network_acl_id()), a.tags())
        ),
        3 => each!(
            tx,
            client.describe_security_groups().filters(of_vpc("vpc-id")),
            |g| named(
                id(g.group_id()).map(|mut r| {
                    r.name = g.group_name().unwrap_or(&r.name).to_string();
                    r
                }),
                g.tags()
            )
        ),
        4 => each!(
            tx,
            client
                .describe_internet_gateways()
                .filters(of_vpc("attachment.vpc-id")),
            |g| named(id(g.internet_gateway_id()), g.tags())
        ),
        // A deleted NAT gateway stays listed for a while; it holds nothing.
        5 => each!(
            tx,
            client.describe_nat_gateways().filter(of_vpc("vpc-id")),
            |n| (n.state() != Some(&NatGatewayState::Deleted))
                .then(|| named(id(n.nat_gateway_id()), n.tags()))
                .flatten()
        ),
        6 => each!(
            tx,
            client.describe_vpc_endpoints().filters(of_vpc("vpc-id")),
            |e| named(id(e.vpc_endpoint_id()), e.tags())
        ),
        _ => false,
    })
}

/// What one VPC resource names: its VPC, and for each kind what its
/// console page links to.
pub(super) async fn vpc_resource_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.ec2_client();
    let source_id = source.id.as_str();
    let id = |id: Option<&str>| ec2_id(&config, id.unwrap_or_default());
    let filter = |name: &str, value: &str| Filter::builder().name(name).values(value).build();
    let mut found: Vec<Option<Resource>> = Vec::new();
    match source.kind {
        // The console shows a subnet with its VPC, its route table (its own,
        // else the main one of the VPC) and its network ACL.
        ResourceKind::Subnet => {
            let resp = client
                .describe_subnets()
                .subnet_ids(source_id)
                .send()
                .await?;
            for subnet in resp.subnets() {
                let Some(vpc) = subnet.vpc_id() else {
                    continue;
                };
                found.push(id(Some(vpc)));
                let (tables, acls) = tokio::join!(
                    client
                        .describe_route_tables()
                        .filters(filter("vpc-id", vpc))
                        .into_paginator()
                        .items()
                        .send()
                        .collect::<Result<Vec<_>, _>>(),
                    client
                        .describe_network_acls()
                        .filters(filter("association.subnet-id", source_id))
                        .into_paginator()
                        .items()
                        .send()
                        .collect::<Result<Vec<_>, _>>(),
                );
                let tables = tables?;
                let associated = |main: bool| {
                    tables.iter().find(|t| {
                        t.associations().iter().any(|a| {
                            if main {
                                a.main() == Some(true)
                            } else {
                                a.subnet_id() == Some(source_id)
                            }
                        })
                    })
                };
                if let Some(table) = associated(false).or_else(|| associated(true)) {
                    found.push(named(id(table.route_table_id()), table.tags()));
                }
                for acl in acls? {
                    found.push(named(id(acl.network_acl_id()), acl.tags()));
                }
            }
        }
        ResourceKind::RouteTable => {
            let resp = client
                .describe_route_tables()
                .route_table_ids(source_id)
                .send()
                .await?;
            for table in resp.route_tables() {
                found.push(id(table.vpc_id()));
                for association in table.associations() {
                    found.push(id(association.subnet_id()));
                    found.push(id(association.gateway_id()));
                }
                for route in table.routes() {
                    for target in [
                        route.gateway_id(),
                        route.nat_gateway_id(),
                        route.network_interface_id(),
                        route.instance_id(),
                        route.vpc_peering_connection_id(),
                        route.transit_gateway_id(),
                        route.egress_only_internet_gateway_id(),
                        route.carrier_gateway_id(),
                        route.local_gateway_id(),
                    ] {
                        found.push(id(target));
                    }
                }
            }
        }
        ResourceKind::NetworkAcl => {
            let resp = client
                .describe_network_acls()
                .network_acl_ids(source_id)
                .send()
                .await?;
            for acl in resp.network_acls() {
                found.push(id(acl.vpc_id()));
                for association in acl.associations() {
                    found.push(id(association.subnet_id()));
                }
            }
        }
        // The groups its rules name; one in another account keeps that
        // account in its ARN.
        ResourceKind::SecurityGroup => {
            let resp = client
                .describe_security_groups()
                .group_ids(source_id)
                .send()
                .await?;
            for group in resp.security_groups() {
                found.push(id(group.vpc_id()));
                let rules = group.ip_permissions().iter();
                for pair in rules
                    .chain(group.ip_permissions_egress())
                    .flat_map(|rule| rule.user_id_group_pairs())
                {
                    let Some(group_id) = pair.group_id() else {
                        continue;
                    };
                    found.push(match pair.user_id() {
                        Some(owner)
                            if !config.account_id.is_empty() && owner != config.account_id =>
                        {
                            Resource::from_arn(&format!(
                                "arn:{}:ec2:{}:{owner}:security-group/{group_id}",
                                crate::arn::partition(&config),
                                config.region
                            ))
                        }
                        _ => id(Some(group_id)),
                    });
                }
            }
        }
        ResourceKind::InternetGateway => {
            let resp = client
                .describe_internet_gateways()
                .internet_gateway_ids(source_id)
                .send()
                .await?;
            for gateway in resp.internet_gateways() {
                for attachment in gateway.attachments() {
                    found.push(id(attachment.vpc_id()));
                }
            }
        }
        ResourceKind::VpcEndpoint => {
            let resp = client
                .describe_vpc_endpoints()
                .vpc_endpoint_ids(source_id)
                .send()
                .await?;
            for endpoint in resp.vpc_endpoints() {
                found.push(id(endpoint.vpc_id()));
                let ids = endpoint
                    .subnet_ids()
                    .iter()
                    .chain(endpoint.route_table_ids())
                    .chain(endpoint.network_interface_ids());
                for linked in ids {
                    found.push(id(Some(linked)));
                }
                for group in endpoint.groups() {
                    found.push(id(group.group_id()));
                }
            }
        }
        ResourceKind::ElasticIp => {
            let resp = client
                .describe_addresses()
                .allocation_ids(source_id)
                .send()
                .await?;
            for address in resp.addresses() {
                found.push(id(address.instance_id()));
                found.push(id(address.network_interface_id()));
            }
        }
        ResourceKind::NatGateway => {
            let resp = client
                .describe_nat_gateways()
                .nat_gateway_ids(source_id)
                .send()
                .await?;
            for gateway in resp.nat_gateways() {
                found.push(id(gateway.vpc_id()));
                found.push(id(gateway.subnet_id()));
                for address in gateway.nat_gateway_addresses() {
                    found.push(id(address.allocation_id()));
                    found.push(id(address.network_interface_id()));
                }
            }
        }
        // The console shows a transit gateway with its attachments (the VPC,
        // VPN connection or peer gateway of each) and its route tables.
        ResourceKind::TransitGateway => {
            let of_gateway = || filter("transit-gateway-id", source_id);
            let mut attachments = client
                .describe_transit_gateway_attachments()
                .filters(of_gateway())
                .into_paginator()
                .items()
                .send();
            let mut peerings = Vec::new();
            let mut count = 0;
            while let Some(attachment) = attachments.next().await {
                let attachment = attachment?;
                match attachment.resource_type().map(|t| t.as_str()) {
                    Some("peering") => peerings
                        .extend(attachment.transit_gateway_attachment_id().map(String::from)),
                    Some("vpc" | "vpn") => found.push(id(attachment.resource_id())),
                    _ => {}
                }
                count += 1;
                if count >= RESULT_LIMIT {
                    break;
                }
            }
            if !peerings.is_empty() {
                let resp = client
                    .describe_transit_gateway_peering_attachments()
                    .set_transit_gateway_attachment_ids(Some(peerings))
                    .send()
                    .await?;
                for peering in resp.transit_gateway_peering_attachments() {
                    // The side that is not this gateway, in its own Region
                    // and account.
                    let peer = [peering.requester_tgw_info(), peering.accepter_tgw_info()]
                        .into_iter()
                        .flatten()
                        .find(|info| info.transit_gateway_id() != Some(source_id));
                    let Some(peer) = peer else { continue };
                    let (Some(gateway), Some(region), Some(owner)) =
                        (peer.transit_gateway_id(), peer.region(), peer.owner_id())
                    else {
                        continue;
                    };
                    found.push(Resource::from_arn(&format!(
                        "arn:{}:ec2:{region}:{owner}:transit-gateway/{gateway}",
                        crate::arn::partition(&config)
                    )));
                }
            }
            let mut tables = client
                .describe_transit_gateway_route_tables()
                .filters(of_gateway())
                .into_paginator()
                .items()
                .send();
            let mut count = 0;
            while let Some(table) = tables.next().await {
                found.push(id(table?.transit_gateway_route_table_id()));
                count += 1;
                if count >= RESULT_LIMIT {
                    break;
                }
            }
        }
        _ => {}
    }
    // Each once (several routes may name one gateway), never the source.
    let mut seen = std::collections::HashSet::new();
    for resource in found.into_iter().flatten() {
        if resource.id != source.id && seen.insert((resource.kind, resource.id.clone())) {
            push(&tx, resource).await;
        }
    }
    Ok(false)
}
