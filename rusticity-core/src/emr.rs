//! Read-only Amazon EMR clusters, as the console Clusters list and cluster
//! page show them: ListClusters (the newest first), then one cluster with
//! DescribeCluster, its instance groups or fleets, its latest steps, its
//! bootstrap actions and its auto-termination policy, each failing on its
//! own. Nothing is ever started, changed, added or terminated.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::{every_page, Pagination, StopReason};
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_emr::types::{
    Cluster as SdkCluster, ClusterStatus, ClusterSummary, InstanceCollectionType,
};
use aws_smithy_types::DateTime;

/// The pages of clusters read: the newest come first.
/// shortcut: older clusters are left out; upgrade by paging on demand.
const CLUSTER_PAGES: usize = 10;
/// The pages read before a tab read stops.
const PAGES: usize = 100;
/// The latest steps shown.
/// shortcut: older steps are left out; upgrade by paging on demand.
const STEPS: usize = 50;

/// One cluster, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cluster {
    pub name: String,
    /// `j-2AXXXXXXGAPLF`.
    pub id: String,
    pub arn: String,
    /// `STARTING`, `BOOTSTRAPPING`, `RUNNING`, `WAITING`, `TERMINATING`,
    /// `TERMINATED` or `TERMINATED_WITH_ERRORS`.
    pub state: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    /// From the time the cluster was ready to its end, or to now while it
    /// lives; none before it was ready.
    pub elapsed_seconds: Option<i64>,
    pub normalized_instance_hours: Option<i32>,
}

/// One instance group or fleet of a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstanceGroup {
    pub name: String,
    /// `Primary`, `Core` or `Task`.
    pub node_type: String,
    /// `On-Demand`, `Spot`, or both for a fleet.
    pub market: String,
    /// A fleet may list several.
    pub instance_type: String,
    pub requested: Option<i32>,
    pub running: Option<i32>,
    pub state: String,
}

/// One step of a cluster. Its arguments are never read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub state: String,
    pub action_on_failure: String,
    pub start: String,
    pub end: String,
    pub elapsed_seconds: Option<i64>,
}

/// One bootstrap action.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BootstrapAction {
    pub name: String,
    pub script_path: String,
    pub args: Vec<String>,
}

/// The page of one cluster.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusterDetail {
    pub cluster: Cluster,
    /// `code: message` of the last change of state.
    pub state_reason: String,
    pub ready: String,
    pub ended: String,
    /// `INSTANCE_GROUP` or `INSTANCE_FLEET`.
    pub collection: String,
    pub release_label: String,
    /// `Hadoop 3.3.6`.
    pub applications: Vec<String>,
    /// Terminate after the last step.
    pub auto_terminate: Option<bool>,
    pub termination_protected: Option<bool>,
    pub step_concurrency: Option<i32>,
    pub log_uri: String,
    pub service_role: String,
    pub instance_profile: String,
    pub subnet: String,
    pub primary_security_group: String,
    pub core_security_group: String,
    pub service_access_security_group: String,
    pub additional_primary_security_groups: Vec<String>,
    pub additional_core_security_groups: Vec<String>,
    pub primary_public_dns: String,
    pub security_configuration: String,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
    /// The idle seconds before the cluster ends itself; none without a
    /// policy. The error alone when the read failed.
    pub idle_timeout: std::result::Result<Option<i64>, String>,
    pub instances: std::result::Result<Vec<InstanceGroup>, String>,
    /// Newest first.
    pub steps: std::result::Result<Vec<Step>, String>,
    pub bootstrap_actions: std::result::Result<Vec<BootstrapAction>, String>,
}

fn secs(time: Option<&DateTime>) -> Option<i64> {
    time.map(|t| t.secs())
}

/// Whole seconds from `from` to `to`, or to `now` while there is no end.
fn elapsed(from: Option<i64>, to: Option<i64>, now: i64) -> Option<i64> {
    Some((to.unwrap_or(now) - from?).max(0))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn row(
    name: Option<&str>,
    id: Option<&str>,
    arn: Option<&str>,
    status: Option<&ClusterStatus>,
    hours: Option<i32>,
    now: i64,
) -> Cluster {
    let timeline = status.and_then(|s| s.timeline());
    Cluster {
        name: text(name),
        id: text(id),
        arn: text(arn),
        state: text(status.and_then(|s| s.state()).map(|s| s.as_str())),
        created: utc(timeline.and_then(|t| t.creation_date_time())),
        elapsed_seconds: elapsed(
            secs(timeline.and_then(|t| t.ready_date_time())),
            secs(timeline.and_then(|t| t.end_date_time())),
            now,
        ),
        normalized_instance_hours: hours,
    }
}

fn summary(c: &ClusterSummary, now: i64) -> Cluster {
    row(
        c.name(),
        c.id(),
        c.cluster_arn(),
        c.status(),
        c.normalized_instance_hours(),
        now,
    )
}

fn detail(c: &SdkCluster, now: i64) -> ClusterDetail {
    let status = c.status();
    let timeline = status.and_then(|s| s.timeline());
    let reason = status
        .and_then(|s| s.state_change_reason())
        .map(|r| {
            [r.code().map(|c| c.as_str()), r.message()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(": ")
        })
        .unwrap_or_default();
    let ec2 = c.ec2_instance_attributes();
    let applications = c
        .applications()
        .iter()
        .map(|a| {
            [a.name(), a.version()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    ClusterDetail {
        cluster: row(
            c.name(),
            c.id(),
            c.cluster_arn(),
            status,
            c.normalized_instance_hours(),
            now,
        ),
        state_reason: reason,
        ready: utc(timeline.and_then(|t| t.ready_date_time())),
        ended: utc(timeline.and_then(|t| t.end_date_time())),
        collection: text(c.instance_collection_type().map(|t| t.as_str())),
        release_label: text(c.release_label()),
        applications,
        auto_terminate: c.auto_terminate(),
        termination_protected: c.termination_protected(),
        step_concurrency: c.step_concurrency_level(),
        log_uri: text(c.log_uri()),
        service_role: text(c.service_role()),
        instance_profile: text(ec2.and_then(|e| e.iam_instance_profile())),
        subnet: text(ec2.and_then(|e| e.ec2_subnet_id())),
        primary_security_group: text(ec2.and_then(|e| e.emr_managed_master_security_group())),
        core_security_group: text(ec2.and_then(|e| e.emr_managed_slave_security_group())),
        service_access_security_group: text(ec2.and_then(|e| e.service_access_security_group())),
        additional_primary_security_groups: ec2
            .map(|e| e.additional_master_security_groups().to_vec())
            .unwrap_or_default(),
        additional_core_security_groups: ec2
            .map(|e| e.additional_slave_security_groups().to_vec())
            .unwrap_or_default(),
        primary_public_dns: text(c.master_public_dns_name()),
        security_configuration: text(c.security_configuration()),
        tags: crate::tags::sorted(
            c.tags()
                .iter()
                .map(|t| (t.key().unwrap_or_default(), t.value().unwrap_or_default())),
        ),
        idle_timeout: Ok(None),
        instances: Ok(Vec::new()),
        steps: Ok(Vec::new()),
        bootstrap_actions: Ok(Vec::new()),
    }
}

/// `Primary` for `MASTER`, as the console names the node types.
fn node_type(raw: &str) -> String {
    match raw {
        "MASTER" => "Primary".into(),
        "CORE" => "Core".into(),
        "TASK" => "Task".into(),
        other => other.to_string(),
    }
}

/// `On-Demand` for `ON_DEMAND`.
fn market(raw: &str) -> String {
    match raw {
        "ON_DEMAND" => "On-Demand".into(),
        "SPOT" => "Spot".into(),
        other => other.to_string(),
    }
}

pub struct EmrClient {
    config: AwsConfig,
}

impl EmrClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The newest clusters, in the order the API returns them: the first
    /// [`CLUSTER_PAGES`] pages.
    pub async fn list_clusters(&self) -> Result<Vec<Cluster>> {
        let client = self.config.emr_client();
        let what = "EMR ListClusters";
        let now = now();
        let mut pagination = Pagination::new(CLUSTER_PAGES);
        let mut marker = None;
        let mut rows = Vec::new();
        loop {
            let call = client.list_clusters().set_marker(marker.take()).send();
            let page = bounded(what, call).await?;
            rows.extend(page.clusters().iter().map(|c| summary(c, now)));
            match pagination.advance(page.marker().map(str::to_string)) {
                Ok(Some(next)) => marker = Some(next),
                Ok(None) | Err(StopReason::PageLimit | StopReason::ResultLimit) => break,
                Err(StopReason::RepeatedToken) => {
                    return Err(anyhow!(
                        "{what} returned a repeated pagination token; aborting"
                    ))
                }
            }
        }
        Ok(rows)
    }

    /// The cluster `id` alone, with no tab read.
    async fn cluster(&self, id: &str) -> Result<ClusterDetail> {
        let call = self
            .config
            .emr_client()
            .describe_cluster()
            .cluster_id(id)
            .send();
        let out = bounded("EMR DescribeCluster", call).await?;
        out.cluster()
            .filter(|c| !c.id().unwrap_or_default().is_empty())
            .map(|c| detail(c, now()))
            .ok_or_else(|| anyhow!("EMR cluster not found or not accessible: {id}"))
    }

    /// What the cluster `id` runs in and with: its subnet and security
    /// groups, then the ARNs of its service role, its instance profile and
    /// its log bucket.
    pub async fn references(&self, id: &str) -> Result<(ClusterDetail, Vec<String>)> {
        let d = self.cluster(id).await?;
        let config = &self.config;
        // The API names a role or a profile by its name or by its ARN.
        let iam = |kind: &str, name: &str| match name {
            "" => String::new(),
            arn if arn.starts_with("arn:") => arn.to_string(),
            name => crate::arn::format(config, "iam", "", &format!("{kind}/{name}")),
        };
        let mut arns = vec![
            iam("role", &d.service_role),
            iam("instance-profile", &d.instance_profile),
            // `s3n://` and `s3a://` name a bucket as `s3://` does.
            match d.log_uri.split_once("://") {
                Some((_, path)) => crate::arn::bucket(config, path),
                None => String::new(),
            },
        ];
        arns.retain(|a| !a.is_empty());
        Ok((d, arns))
    }

    /// The page of the cluster `id`: the cluster, then its instances,
    /// steps, bootstrap actions and auto-termination policy at once.
    pub async fn cluster_details(&self, id: &str) -> Result<ClusterDetail> {
        let mut d = self.cluster(id).await?;
        let fleets = d.collection == InstanceCollectionType::InstanceFleet.as_str();
        let (idle, instances, steps, bootstrap) = tokio::join!(
            self.idle_timeout(id),
            self.instances(id, fleets),
            self.steps(id),
            self.bootstrap_actions(id)
        );
        d.idle_timeout = idle;
        d.instances = instances;
        d.steps = steps;
        d.bootstrap_actions = bootstrap;
        Ok(d)
    }

    async fn idle_timeout(&self, id: &str) -> std::result::Result<Option<i64>, String> {
        let call = self
            .config
            .emr_client()
            .get_auto_termination_policy()
            .cluster_id(id)
            .send();
        let out = section("EMR GetAutoTerminationPolicy", call).await?;
        Ok(out.auto_termination_policy().and_then(|p| p.idle_timeout()))
    }

    /// The instance groups, or the fleets, of the cluster.
    async fn instances(
        &self,
        id: &str,
        fleets: bool,
    ) -> std::result::Result<Vec<InstanceGroup>, String> {
        let client = self.config.emr_client();
        if fleets {
            let what = "EMR ListInstanceFleets";
            return every_page(what, PAGES, String::from, |marker| {
                let call = client
                    .list_instance_fleets()
                    .cluster_id(id)
                    .set_marker(marker)
                    .send();
                async move {
                    let page = section(what, call).await?;
                    let rows = page
                        .instance_fleets()
                        .iter()
                        .map(|f| {
                            let (od, spot) =
                                (f.target_on_demand_capacity(), f.target_spot_capacity());
                            let markets = [("ON_DEMAND", od), ("SPOT", spot)]
                                .into_iter()
                                .filter(|(_, n)| n.unwrap_or(0) > 0)
                                .map(|(m, _)| market(m))
                                .collect::<Vec<_>>();
                            let types = f
                                .instance_type_specifications()
                                .iter()
                                .filter_map(|s| s.instance_type())
                                .collect::<Vec<_>>();
                            let total = |a: Option<i32>, b: Option<i32>| {
                                (a.is_some() || b.is_some())
                                    .then(|| a.unwrap_or(0) + b.unwrap_or(0))
                            };
                            InstanceGroup {
                                name: text(f.name()),
                                node_type: node_type(&text(
                                    f.instance_fleet_type().map(|t| t.as_str()),
                                )),
                                market: markets.join(" and "),
                                instance_type: types.join(", "),
                                requested: total(od, spot),
                                running: total(
                                    f.provisioned_on_demand_capacity(),
                                    f.provisioned_spot_capacity(),
                                ),
                                state: text(f.status().and_then(|s| s.state()).map(|s| s.as_str())),
                            }
                        })
                        .collect();
                    Ok((rows, page.marker().map(str::to_string)))
                }
            })
            .await;
        }
        let what = "EMR ListInstanceGroups";
        every_page(what, PAGES, String::from, |marker| {
            let call = client
                .list_instance_groups()
                .cluster_id(id)
                .set_marker(marker)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .instance_groups()
                    .iter()
                    .map(|g| InstanceGroup {
                        name: text(g.name()),
                        node_type: node_type(&text(g.instance_group_type().map(|t| t.as_str()))),
                        market: market(&text(g.market().map(|m| m.as_str()))),
                        instance_type: text(g.instance_type()),
                        requested: g.requested_instance_count(),
                        running: g.running_instance_count(),
                        state: text(g.status().and_then(|s| s.state()).map(|s| s.as_str())),
                    })
                    .collect();
                Ok((rows, page.marker().map(str::to_string)))
            }
        })
        .await
    }

    /// The latest [`STEPS`] steps, newest first.
    async fn steps(&self, id: &str) -> std::result::Result<Vec<Step>, String> {
        let client = self.config.emr_client();
        let what = "EMR ListSteps";
        let mut pagination = Pagination::new(PAGES);
        let mut marker = None;
        let mut rows: Vec<Step> = Vec::new();
        let now = now();
        loop {
            let call = client
                .list_steps()
                .cluster_id(id)
                .set_marker(marker.take())
                .send();
            let page = section(what, call).await?;
            rows.extend(page.steps().iter().map(|s| {
                let timeline = s.status().and_then(|s| s.timeline());
                let (start, end) = (
                    secs(timeline.and_then(|t| t.start_date_time())),
                    secs(timeline.and_then(|t| t.end_date_time())),
                );
                Step {
                    name: text(s.name()),
                    state: text(s.status().and_then(|s| s.state()).map(|s| s.as_str())),
                    action_on_failure: text(s.action_on_failure().map(|a| a.as_str())),
                    start: utc(timeline.and_then(|t| t.start_date_time())),
                    end: utc(timeline.and_then(|t| t.end_date_time())),
                    elapsed_seconds: elapsed(start, end, now),
                }
            }));
            if rows.len() >= STEPS {
                rows.truncate(STEPS);
                return Ok(rows);
            }
            match pagination.advance(page.marker().map(str::to_string)) {
                Ok(Some(next)) => marker = Some(next),
                Ok(None) => return Ok(rows),
                Err(StopReason::RepeatedToken) => {
                    return Err(format!(
                        "{what} returned a repeated pagination token; aborting"
                    ))
                }
                Err(_) => {
                    return Err(format!(
                        "{what} exceeded {PAGES} pages; the list is incomplete"
                    ))
                }
            }
        }
    }

    async fn bootstrap_actions(
        &self,
        id: &str,
    ) -> std::result::Result<Vec<BootstrapAction>, String> {
        let client = self.config.emr_client();
        let what = "EMR ListBootstrapActions";
        every_page(what, PAGES, String::from, |marker| {
            let call = client
                .list_bootstrap_actions()
                .cluster_id(id)
                .set_marker(marker)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .bootstrap_actions()
                    .iter()
                    .map(|a| BootstrapAction {
                        name: text(a.name()),
                        script_path: text(a.script_path()),
                        args: a.args().to_vec(),
                    })
                    .collect();
                Ok((rows, page.marker().map(str::to_string)))
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests;
