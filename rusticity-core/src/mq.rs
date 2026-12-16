//! Read-only Amazon MQ brokers, as the console Brokers list and broker page
//! show them: ListBrokers, every page; then one broker with DescribeBroker,
//! its users (ListUsers, usernames and pending changes only) and the
//! revisions of its current configuration (ListConfigurationRevisions), each
//! failing on its own. No password, message or queue is read, and nothing is
//! ever created, rebooted, changed or deleted.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_mq::types::Configurations;

/// The pages read before a list stops.
const PAGES: usize = 100;

/// One broker, as the list shows it. ListBrokers does not return the engine
/// version: the page shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Broker {
    pub name: String,
    /// `b-1234a5b6-78cd-901e-2fgh-3i45j6k178l9`: the ID every call takes.
    pub id: String,
    pub arn: String,
    /// `RUNNING`, `CREATION_IN_PROGRESS`, `REBOOT_IN_PROGRESS`, ...
    pub state: String,
    /// `ACTIVEMQ` or `RABBITMQ`.
    pub engine_type: String,
    /// `SINGLE_INSTANCE`, `ACTIVE_STANDBY_MULTI_AZ` or `CLUSTER_MULTI_AZ`.
    pub deployment_mode: String,
    pub instance_type: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
}

/// One user of a broker: never its password.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct User {
    pub username: String,
    /// `CREATE`, `UPDATE` or `DELETE`; empty when none is pending.
    pub pending_change: String,
}

/// One revision of a configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revision {
    pub revision: Option<i32>,
    pub created: String,
    pub description: String,
}

/// The page of one broker.
#[derive(Debug, Clone, PartialEq)]
pub struct BrokerDetail {
    pub broker: Broker,
    pub engine_version: String,
    /// The version a pending upgrade moves to.
    pub pending_engine_version: String,
    /// The console URL of each instance of the broker.
    pub console_urls: Vec<String>,
    /// The endpoints of every instance.
    pub endpoints: Vec<String>,
    /// `SIMPLE`, `LDAP` or `CONFIG_MANAGED`.
    pub authentication_strategy: String,
    pub publicly_accessible: Option<bool>,
    pub kms_key: String,
    pub aws_owned_key: Option<bool>,
    /// `MONDAY 03:00 UTC`.
    pub maintenance_window: String,
    pub auto_minor_version_upgrade: Option<bool>,
    /// `EBS` or `EFS`.
    pub storage_type: String,
    pub general_logs: Option<bool>,
    pub general_log_group: String,
    pub audit_logs: Option<bool>,
    pub audit_log_group: String,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    pub configuration_id: String,
    pub configuration_revision: Option<i32>,
    /// Sorted by key; from DescribeBroker itself.
    pub tags: Vec<(String, String)>,
    /// By username; the error alone when the read failed.
    pub users: std::result::Result<Vec<User>, String>,
    /// Newest revision first; empty when the broker has no configuration.
    pub revisions: std::result::Result<Vec<Revision>, String>,
}

fn state(summary: Option<&aws_sdk_mq::types::BrokerState>) -> String {
    text(summary.map(|s| s.as_str()))
}

/// `MONDAY 03:00 UTC`.
fn window(w: Option<&aws_sdk_mq::types::WeeklyStartTime>) -> String {
    let Some(w) = w else {
        return String::new();
    };
    [
        w.day_of_week().map(|d| d.as_str()),
        w.time_of_day(),
        w.time_zone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
}

fn current(configurations: Option<&Configurations>) -> (String, Option<i32>) {
    let id = configurations.and_then(|c| c.current());
    (text(id.and_then(|i| i.id())), id.and_then(|i| i.revision()))
}

pub struct MqClient {
    config: AwsConfig,
}

impl MqClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every broker, by name.
    pub async fn list_brokers(&self) -> Result<Vec<Broker>> {
        let client = self.config.mq_client();
        let what = "Amazon MQ ListBrokers";
        let mut brokers: Vec<Broker> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client.list_brokers().set_next_token(token).send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page
                    .broker_summaries()
                    .iter()
                    .map(|b| Broker {
                        name: text(b.broker_name()),
                        id: text(b.broker_id()),
                        arn: text(b.broker_arn()),
                        state: state(b.broker_state()),
                        engine_type: text(b.engine_type().map(|e| e.as_str())),
                        deployment_mode: text(b.deployment_mode().map(|d| d.as_str())),
                        instance_type: text(b.host_instance_type()),
                        created: utc(b.created()),
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        brokers.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(brokers)
    }

    /// The broker `id` alone, with no tab read.
    async fn broker(&self, id: &str) -> Result<BrokerDetail> {
        let call = self
            .config
            .mq_client()
            .describe_broker()
            .broker_id(id)
            .send();
        let o = bounded("Amazon MQ DescribeBroker", call).await?;
        if o.broker_id().unwrap_or_default().is_empty() {
            return Err(anyhow!(
                "Amazon MQ broker not found or not accessible: {id}"
            ));
        }
        let (configuration_id, configuration_revision) = current(o.configurations());
        let encryption = o.encryption_options();
        let logs = o.logs();
        Ok(BrokerDetail {
            broker: Broker {
                name: text(o.broker_name()),
                id: text(o.broker_id()),
                arn: text(o.broker_arn()),
                state: state(o.broker_state()),
                engine_type: text(o.engine_type().map(|e| e.as_str())),
                deployment_mode: text(o.deployment_mode().map(|d| d.as_str())),
                instance_type: text(o.host_instance_type()),
                created: utc(o.created()),
            },
            engine_version: text(o.engine_version()),
            pending_engine_version: text(o.pending_engine_version()),
            console_urls: o
                .broker_instances()
                .iter()
                .filter_map(|i| i.console_url())
                .map(str::to_string)
                .collect(),
            endpoints: o
                .broker_instances()
                .iter()
                .flat_map(|i| i.endpoints().iter().cloned())
                .collect(),
            authentication_strategy: text(o.authentication_strategy().map(|a| a.as_str())),
            publicly_accessible: o.publicly_accessible(),
            kms_key: text(encryption.and_then(|e| e.kms_key_id())),
            aws_owned_key: encryption.and_then(|e| e.use_aws_owned_key()),
            maintenance_window: window(o.maintenance_window_start_time()),
            auto_minor_version_upgrade: o.auto_minor_version_upgrade(),
            storage_type: text(o.storage_type().map(|t| t.as_str())),
            general_logs: logs.and_then(|l| l.general()),
            general_log_group: text(logs.and_then(|l| l.general_log_group())),
            audit_logs: logs.and_then(|l| l.audit()),
            audit_log_group: text(logs.and_then(|l| l.audit_log_group())),
            subnets: o.subnet_ids().to_vec(),
            security_groups: o.security_groups().to_vec(),
            configuration_id,
            configuration_revision,
            tags: crate::tags::sorted(o.tags().into_iter().flatten()),
            users: Ok(Vec::new()),
            revisions: Ok(Vec::new()),
        })
    }

    /// What the broker `id` runs in and with: its subnets and security
    /// groups, then the ARNs of its KMS key and its log groups.
    pub async fn references(&self, id: &str) -> Result<(BrokerDetail, Vec<String>)> {
        let d = self.broker(id).await?;
        let config = &self.config;
        let key = match d.kms_key.as_str() {
            "" => String::new(),
            key if key.starts_with("arn:") => key.to_string(),
            key => crate::arn::regional(config, "kms", &format!("key/{key}")),
        };
        let mut arns = vec![key];
        for (on, group) in [
            (d.general_logs, &d.general_log_group),
            (d.audit_logs, &d.audit_log_group),
        ] {
            if on == Some(true) && !group.is_empty() {
                arns.push(crate::arn::regional(
                    config,
                    "logs",
                    &format!("log-group:{group}"),
                ));
            }
        }
        arns.retain(|a| !a.is_empty());
        Ok((d, arns))
    }

    /// The page of the broker `id`: the broker, then its users and the
    /// revisions of its configuration at once.
    pub async fn broker_details(&self, id: &str) -> Result<BrokerDetail> {
        let mut d = self.broker(id).await?;
        let (users, revisions) = tokio::join!(self.users(id), self.revisions(&d.configuration_id));
        d.users = users;
        d.revisions = revisions;
        Ok(d)
    }

    /// Usernames and pending changes only.
    async fn users(&self, id: &str) -> std::result::Result<Vec<User>, String> {
        let client = self.config.mq_client();
        let what = "Amazon MQ ListUsers";
        let mut users: Vec<User> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_users()
                .broker_id(id)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .users()
                    .iter()
                    .map(|u| User {
                        username: text(u.username()),
                        pending_change: text(u.pending_change().map(|c| c.as_str())),
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        users.sort_by(|a, b| a.username.cmp(&b.username));
        Ok(users)
    }

    /// The revisions of configuration `configuration`, newest first; a
    /// broker with none (RabbitMQ) is not asked.
    async fn revisions(&self, configuration: &str) -> std::result::Result<Vec<Revision>, String> {
        if configuration.is_empty() {
            return Ok(Vec::new());
        }
        let client = self.config.mq_client();
        let what = "Amazon MQ ListConfigurationRevisions";
        let mut revisions: Vec<Revision> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_configuration_revisions()
                .configuration_id(configuration)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .revisions()
                    .iter()
                    .map(|r| Revision {
                        revision: r.revision(),
                        created: utc(r.created()),
                        description: text(r.description()),
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        revisions.sort_by_key(|r| std::cmp::Reverse(r.revision));
        Ok(revisions)
    }
}

#[cfg(test)]
mod tests;
