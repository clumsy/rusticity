use crate::config::AwsConfig;
use crate::metrics::{MetricQuery, MetricReader};
use crate::time::utc;
use anyhow::Result;
use aws_sdk_cloudwatch::types::Statistic;

pub mod detail;

/// One row of the instance list, from DescribeInstances and one
/// Region-wide DescribeInstanceStatus. Empty means not returned; flags read
/// `Yes`/`No` or `Enabled`/`Disabled`.
#[derive(Clone, Debug, Default)]
pub struct Instance {
    pub instance_id: String,
    pub name: String,
    pub state: String,
    pub instance_type: String,
    pub availability_zone: String,
    pub public_ipv4_dns: String,
    pub public_ipv4_address: String,
    /// Public addresses Amazon does not own, from the interfaces.
    pub elastic_ip: String,
    pub ipv6_ips: String,
    pub monitoring: String,
    pub security_groups: String,
    pub key_name: String,
    pub launch_time: String,
    pub platform_details: String,
    /// `2/2 checks passed`; empty when the status read failed.
    pub status_checks: String,
    pub alarm_status: String,
    pub private_ip_address: String,
    pub private_dns_name: String,
    pub security_group_ids: String,
    pub owner_id: String,
    pub volume_id: String,
    pub root_device_name: String,
    pub root_device_type: String,
    pub ebs_optimized: String,
    pub image_id: String,
    pub kernel_id: String,
    pub ramdisk_id: String,
    pub ami_launch_index: String,
    pub reservation_id: String,
    pub vpc_id: String,
    pub subnet_ids: String,
    pub instance_lifecycle: String,
    pub architecture: String,
    pub virtualization_type: String,
    pub platform: String,
    pub iam_instance_profile_arn: String,
    pub tenancy: String,
    pub affinity: String,
    pub host_id: String,
    pub placement_group: String,
    pub partition_number: String,
    pub capacity_reservation_id: String,
    pub state_transition_reason_code: String,
    pub state_transition_reason_message: String,
    pub stop_hibernation_behavior: String,
    pub outpost_arn: String,
    pub product_codes: String,
    pub availability_zone_id: String,
    pub imdsv2: String,
    pub usage_operation: String,
    pub managed: String,
    pub operator: String,
    pub boot_mode: String,
    pub auto_recovery: String,
}

pub struct Ec2Client {
    config: AwsConfig,
}

fn yes_no(flag: Option<bool>) -> String {
    match flag {
        Some(true) => "Yes".into(),
        Some(false) => "No".into(),
        None => String::new(),
    }
}

fn first_upper(raw: &str) -> String {
    let mut chars = raw.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The console wording of the two instance checks of one instance.
fn check_summary(status: &aws_sdk_ec2::types::InstanceStatus) -> String {
    let checks = detail::checks(status);
    let both = [checks.system.as_str(), checks.instance.as_str()];
    let passed = both.iter().filter(|c| **c == "ok").count();
    if both.contains(&"initializing") {
        "Initializing".into()
    } else if both.contains(&"insufficient-data") {
        "Insufficient data".into()
    } else if both.iter().all(|c| *c == "not-applicable" || c.is_empty()) {
        String::new()
    } else {
        format!("{passed}/2 checks passed")
    }
}

impl Instance {
    fn from_sdk(
        inst: &aws_sdk_ec2::types::Instance,
        reservation: &aws_sdk_ec2::types::Reservation,
    ) -> Self {
        let text = |v: Option<&str>| v.unwrap_or_default().to_string();
        let name = inst
            .tags()
            .iter()
            .find(|t| t.key() == Some("Name"))
            .map(|t| text(t.value()))
            .unwrap_or_default();
        let join = |items: Vec<&str>| items.join(", ");
        let placement = inst.placement();
        let root = inst.root_device_name();
        let volumes = inst.block_device_mappings();
        let root_volume = volumes
            .iter()
            .find(|m| m.device_name().is_some() && m.device_name() == root)
            .or_else(|| volumes.first())
            .and_then(|m| m.ebs())
            .and_then(|e| e.volume_id());
        let mut subnets: Vec<&str> = inst
            .network_interfaces()
            .iter()
            .filter_map(|n| n.subnet_id())
            .collect();
        subnets.dedup();
        if subnets.is_empty() {
            subnets.extend(inst.subnet_id());
        }
        let elastic: Vec<&str> = inst
            .network_interfaces()
            .iter()
            .flat_map(|n| n.private_ip_addresses())
            .filter_map(|a| a.association())
            .filter(|a| a.ip_owner_id() != Some("amazon"))
            .filter_map(|a| a.public_ip())
            .collect();
        Self {
            instance_id: text(inst.instance_id()),
            name,
            state: text(inst.state().and_then(|s| s.name()).map(|n| n.as_str())),
            instance_type: text(inst.instance_type().map(|t| t.as_str())),
            availability_zone: text(placement.and_then(|p| p.availability_zone())),
            public_ipv4_dns: text(inst.public_dns_name()),
            public_ipv4_address: text(inst.public_ip_address()),
            elastic_ip: join(elastic),
            ipv6_ips: join(
                inst.network_interfaces()
                    .iter()
                    .flat_map(|ni| ni.ipv6_addresses())
                    .filter_map(|ip| ip.ipv6_address())
                    .collect(),
            ),
            monitoring: text(
                inst.monitoring()
                    .and_then(|m| m.state())
                    .map(|s| s.as_str()),
            ),
            security_groups: join(
                inst.security_groups()
                    .iter()
                    .filter_map(|sg| sg.group_name())
                    .collect(),
            ),
            key_name: text(inst.key_name()),
            launch_time: utc(inst.launch_time()),
            platform_details: text(inst.platform_details()),
            status_checks: String::new(),
            alarm_status: String::new(),
            private_ip_address: text(inst.private_ip_address()),
            private_dns_name: text(inst.private_dns_name()),
            security_group_ids: join(
                inst.security_groups()
                    .iter()
                    .filter_map(|sg| sg.group_id())
                    .collect(),
            ),
            owner_id: text(reservation.owner_id()),
            volume_id: text(root_volume),
            root_device_name: text(root),
            root_device_type: text(inst.root_device_type().map(|t| t.as_str())),
            ebs_optimized: yes_no(inst.ebs_optimized()),
            image_id: text(inst.image_id()),
            kernel_id: text(inst.kernel_id()),
            ramdisk_id: text(inst.ramdisk_id()),
            ami_launch_index: inst
                .ami_launch_index()
                .map(|n| n.to_string())
                .unwrap_or_default(),
            reservation_id: text(reservation.reservation_id()),
            vpc_id: text(inst.vpc_id()),
            subnet_ids: join(subnets),
            instance_lifecycle: text(inst.instance_lifecycle().map(|l| l.as_str())),
            architecture: text(inst.architecture().map(|a| a.as_str())),
            virtualization_type: text(inst.virtualization_type().map(|v| v.as_str())),
            platform: text(inst.platform().map(|p| p.as_str())),
            iam_instance_profile_arn: text(inst.iam_instance_profile().and_then(|p| p.arn())),
            tenancy: text(placement.and_then(|p| p.tenancy()).map(|t| t.as_str())),
            affinity: text(placement.and_then(|p| p.affinity())),
            host_id: text(placement.and_then(|p| p.host_id())),
            placement_group: text(placement.and_then(|p| p.group_name())),
            partition_number: placement
                .and_then(|p| p.partition_number())
                .map(|n| n.to_string())
                .unwrap_or_default(),
            capacity_reservation_id: text(inst.capacity_reservation_id()),
            state_transition_reason_code: text(inst.state_reason().and_then(|r| r.code())),
            state_transition_reason_message: text(inst.state_reason().and_then(|r| r.message())),
            stop_hibernation_behavior: match inst.hibernation_options().and_then(|h| h.configured())
            {
                Some(true) => "Enabled".into(),
                Some(false) => "Disabled".into(),
                None => String::new(),
            },
            outpost_arn: text(inst.outpost_arn()),
            product_codes: join(
                inst.product_codes()
                    .iter()
                    .filter_map(|c| c.product_code_id())
                    .collect(),
            ),
            availability_zone_id: text(placement.and_then(|p| p.availability_zone_id())),
            imdsv2: first_upper(&text(
                inst.metadata_options()
                    .and_then(|m| m.http_tokens())
                    .map(|t| t.as_str()),
            )),
            usage_operation: text(inst.usage_operation()),
            managed: yes_no(inst.operator().and_then(|o| o.managed())),
            operator: text(inst.operator().and_then(|o| o.principal())),
            boot_mode: text(inst.boot_mode().map(|b| b.as_str())),
            auto_recovery: first_upper(&text(
                inst.maintenance_options()
                    .and_then(|m| m.auto_recovery())
                    .map(|a| a.as_str()),
            )),
        }
    }
}

impl Ec2Client {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every instance of the Region. The status checks come from one paged
    /// DescribeInstanceStatus for the Region; when it fails only the Status
    /// check column is empty.
    pub async fn list_instances(&self) -> Result<Vec<Instance>> {
        let (instances, checks) = tokio::join!(self.describe_instances(), self.checks());
        let mut instances = instances?;
        for i in &mut instances {
            if let Some(summary) = checks.get(&i.instance_id) {
                i.status_checks = summary.clone();
            }
        }
        Ok(instances)
    }

    /// The check summary of every instance of the Region by ID; empty when
    /// the read fails.
    async fn checks(&self) -> std::collections::HashMap<String, String> {
        let pages = self
            .config
            .ec2_client()
            .describe_instance_status()
            .include_all_instances(true)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = crate::call::section("EC2 DescribeInstanceStatus", pages).await;
        pages
            .unwrap_or_default()
            .iter()
            .flat_map(|page| page.instance_statuses())
            .map(|s| {
                (
                    s.instance_id().unwrap_or_default().to_string(),
                    check_summary(s),
                )
            })
            .collect()
    }

    async fn describe_instances(&self) -> Result<Vec<Instance>> {
        let client = self.config.ec2_client();
        let mut instances = Vec::new();
        let mut next_token: Option<String> = None;

        loop {
            let mut request = client.describe_instances();
            if let Some(token) = next_token {
                request = request.next_token(token);
            }

            let response = request.send().await?;

            for reservation in response.reservations() {
                for inst in reservation.instances() {
                    instances.push(Instance::from_sdk(inst, reservation));
                }
            }

            next_token = response.next_token;
            if next_token.is_none() {
                break;
            }
        }

        Ok(instances)
    }

    /// One instance, fresh, with every detail tab. See [`detail`].
    pub async fn instance_details(&self, instance_id: &str) -> Result<detail::Ec2InstanceDetail> {
        detail::instance_details(&self.config, instance_id).await
    }

    pub async fn get_cpu_metrics(&self, instance_id: &str) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/EC2", "CPUUtilization", Statistic::Average)
            .dimension("InstanceId", instance_id);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 300)
            .await
    }

    pub async fn get_network_in_metrics(&self, instance_id: &str) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/EC2", "NetworkIn", Statistic::Average)
            .dimension("InstanceId", instance_id);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 300)
            .await
    }

    pub async fn get_network_out_metrics(&self, instance_id: &str) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/EC2", "NetworkOut", Statistic::Average)
            .dimension("InstanceId", instance_id);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 300)
            .await
    }

    pub async fn get_network_packets_in_metrics(
        &self,
        instance_id: &str,
    ) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/EC2", "NetworkPacketsIn", Statistic::Average)
            .dimension("InstanceId", instance_id);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 300)
            .await
    }

    pub async fn get_network_packets_out_metrics(
        &self,
        instance_id: &str,
    ) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/EC2", "NetworkPacketsOut", Statistic::Average)
            .dimension("InstanceId", instance_id);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 300)
            .await
    }

    pub async fn get_metadata_no_token_metrics(
        &self,
        instance_id: &str,
    ) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/EC2", "MetadataNoToken", Statistic::Average)
            .dimension("InstanceId", instance_id);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 300)
            .await
    }
}

#[cfg(test)]
mod tests;
