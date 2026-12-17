//! Transit gateways as the VPC console lists them: one paginated
//! DescribeTransitGateways read. The page of one gateway adds
//! DescribeTransitGatewayAttachments and DescribeTransitGatewayRouteTables
//! for the gateway, each failing on its own. Nothing is changed.
use super::{name_tag, resource_arn, VpcClient};
use crate::call::Lazy;
use crate::ec2::detail::Section;
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::{
    Filter, TransitGateway as SdkTransitGateway, TransitGatewayAttachment as SdkAttachment,
    TransitGatewayRouteTable as SdkRouteTable,
};

/// One transit gateway. Empty strings are fields the API did not return;
/// the on/off options keep the API's `enable` and `disable`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransitGateway {
    /// The `Name` tag.
    pub name: String,
    pub transit_gateway_id: String,
    pub owner_id: String,
    /// `available`, `pending`, `modifying`, `deleting` or `deleted`.
    pub state: String,
    pub amazon_side_asn: String,
    pub description: String,
    pub arn: String,
    pub dns_support: String,
    pub vpn_ecmp_support: String,
    pub security_group_referencing_support: String,
    pub default_route_table_association: String,
    pub association_route_table_id: String,
    pub default_route_table_propagation: String,
    pub propagation_route_table_id: String,
    pub auto_accept_shared_attachments: String,
    pub multicast_support: String,
    pub cidr_blocks: Vec<String>,
}

/// One attachment of a transit gateway.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransitGatewayAttachment {
    pub attachment_id: String,
    /// `vpc`, `vpn`, `peering`, `direct-connect-gateway`, `connect` and so
    /// on, as the API names it.
    pub resource_type: String,
    pub resource_id: String,
    pub resource_owner_id: String,
    pub state: String,
    /// The route table the attachment is associated with.
    pub association_route_table_id: String,
}

/// One route table of a transit gateway.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransitGatewayRouteTable {
    pub route_table_id: String,
    /// The `Name` tag.
    pub name: String,
    pub state: String,
    pub default_association: Option<bool>,
    pub default_propagation: Option<bool>,
}

/// The page of one transit gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitGatewayDetail {
    pub gateway: TransitGateway,
    /// By attachment ID, or why they are unavailable.
    pub attachments: Section<TransitGatewayAttachment>,
    /// By route table ID, or why they are unavailable; read when its tab
    /// is first shown.
    pub route_tables: Lazy<Vec<TransitGatewayRouteTable>>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

impl VpcClient {
    /// Every transit gateway in the Region, read-only, sorted by ID.
    pub async fn list_transit_gateways(&self) -> Result<Vec<TransitGateway>> {
        let mut stream = self
            .config
            .ec2_client()
            .describe_transit_gateways()
            .into_paginator()
            .items()
            .send();
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let mut rows = Vec::new();
        while let Some(gateway) = stream.next().await {
            rows.push(TransitGateway::from_sdk(&gateway?, region, partition));
        }
        rows.sort_by(|a, b| a.transit_gateway_id.cmp(&b.transit_gateway_id));
        Ok(rows)
    }

    /// One transit gateway with what its page shows: DescribeTransitGateways
    /// for the gateway and its tags, then its attachments. A gateway that is
    /// not in this Region is an error; the attachments failing only marks
    /// their tab. Its route tables are read when their tab is first shown.
    pub async fn transit_gateway_details(
        &self,
        transit_gateway_id: &str,
    ) -> Result<TransitGatewayDetail> {
        let client = self.config.ec2_client();
        let read = client
            .describe_transit_gateways()
            .transit_gateway_ids(transit_gateway_id)
            .send();
        let described = crate::call::bounded("EC2 DescribeTransitGateways", read).await?;
        let sdk = described
            .transit_gateways()
            .iter()
            .find(|g| g.transit_gateway_id() == Some(transit_gateway_id))
            .ok_or_else(|| {
                anyhow!("Transit gateway {transit_gateway_id} was not found in this Region")
            })?;
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let of_gateway = || {
            Filter::builder()
                .name("transit-gateway-id")
                .values(transit_gateway_id)
                .build()
        };
        let attachments = async {
            let read = client
                .describe_transit_gateway_attachments()
                .filters(of_gateway())
                .into_paginator()
                .items()
                .send()
                .collect::<Result<Vec<_>, _>>();
            crate::call::section("EC2 DescribeTransitGatewayAttachments", read)
                .await
                .map(|rows| {
                    let mut rows: Vec<TransitGatewayAttachment> = rows
                        .iter()
                        .map(TransitGatewayAttachment::from_sdk)
                        .collect();
                    rows.sort_by(|a, b| a.attachment_id.cmp(&b.attachment_id));
                    rows
                })
        };
        Ok(TransitGatewayDetail {
            gateway: TransitGateway::from_sdk(sdk, region, partition),
            attachments: attachments.await,
            route_tables: None,
            tags: crate::tags::sorted(sdk.tags().iter().map(|t| (t.key(), t.value()))),
        })
    }

    /// The route tables of the transit gateway `transit_gateway_id`, by
    /// route table ID.
    pub async fn transit_gateway_route_tables(
        &self,
        transit_gateway_id: &str,
    ) -> Section<TransitGatewayRouteTable> {
        let read = self
            .config
            .ec2_client()
            .describe_transit_gateway_route_tables()
            .filters(
                Filter::builder()
                    .name("transit-gateway-id")
                    .values(transit_gateway_id)
                    .build(),
            )
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let rows = crate::call::section("EC2 DescribeTransitGatewayRouteTables", read).await?;
        let mut rows: Vec<TransitGatewayRouteTable> = rows
            .iter()
            .map(TransitGatewayRouteTable::from_sdk)
            .collect();
        rows.sort_by(|a, b| a.route_table_id.cmp(&b.route_table_id));
        Ok(rows)
    }
}

impl TransitGateway {
    fn from_sdk(gateway: &SdkTransitGateway, region: &str, partition: &str) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        let transit_gateway_id = text(gateway.transit_gateway_id());
        let owner_id = text(gateway.owner_id());
        let options = gateway.options();
        Self {
            name: name_tag(gateway.tags()),
            state: text(gateway.state().map(|s| s.as_str())),
            description: text(gateway.description()),
            arn: gateway.transit_gateway_arn().map_or_else(
                || {
                    resource_arn(
                        partition,
                        region,
                        &owner_id,
                        "transit-gateway",
                        &transit_gateway_id,
                    )
                },
                String::from,
            ),
            amazon_side_asn: options
                .and_then(|o| o.amazon_side_asn())
                .map(|asn| asn.to_string())
                .unwrap_or_default(),
            dns_support: text(options.and_then(|o| o.dns_support()).map(|v| v.as_str())),
            vpn_ecmp_support: text(
                options
                    .and_then(|o| o.vpn_ecmp_support())
                    .map(|v| v.as_str()),
            ),
            security_group_referencing_support: text(
                options
                    .and_then(|o| o.security_group_referencing_support())
                    .map(|v| v.as_str()),
            ),
            default_route_table_association: text(
                options
                    .and_then(|o| o.default_route_table_association())
                    .map(|v| v.as_str()),
            ),
            association_route_table_id: text(
                options.and_then(|o| o.association_default_route_table_id()),
            ),
            default_route_table_propagation: text(
                options
                    .and_then(|o| o.default_route_table_propagation())
                    .map(|v| v.as_str()),
            ),
            propagation_route_table_id: text(
                options.and_then(|o| o.propagation_default_route_table_id()),
            ),
            auto_accept_shared_attachments: text(
                options
                    .and_then(|o| o.auto_accept_shared_attachments())
                    .map(|v| v.as_str()),
            ),
            multicast_support: text(
                options
                    .and_then(|o| o.multicast_support())
                    .map(|v| v.as_str()),
            ),
            cidr_blocks: options
                .map(|o| o.transit_gateway_cidr_blocks().to_vec())
                .unwrap_or_default(),
            transit_gateway_id,
            owner_id,
        }
    }
}

impl TransitGatewayAttachment {
    fn from_sdk(attachment: &SdkAttachment) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            attachment_id: text(attachment.transit_gateway_attachment_id()),
            resource_type: text(attachment.resource_type().map(|t| t.as_str())),
            resource_id: text(attachment.resource_id()),
            resource_owner_id: text(attachment.resource_owner_id()),
            state: text(attachment.state().map(|s| s.as_str())),
            association_route_table_id: text(
                attachment
                    .association()
                    .and_then(|a| a.transit_gateway_route_table_id()),
            ),
        }
    }
}

impl TransitGatewayRouteTable {
    fn from_sdk(table: &SdkRouteTable) -> Self {
        Self {
            route_table_id: table
                .transit_gateway_route_table_id()
                .unwrap_or_default()
                .to_string(),
            name: name_tag(table.tags()),
            state: table
                .state()
                .map(|s| s.as_str())
                .unwrap_or_default()
                .to_string(),
            default_association: table.default_association_route_table(),
            default_propagation: table.default_propagation_route_table(),
        }
    }
}

#[cfg(test)]
mod tests;
