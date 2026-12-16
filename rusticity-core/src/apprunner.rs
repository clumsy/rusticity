//! Read-only AWS App Runner services, as the console Services list and
//! service page show them: ListServices, every page; then one service with
//! DescribeService, its operations (ListOperations), its custom domains
//! (DescribeCustomDomains) and its tags (ListTagsForResource), each failing
//! on its own. Environment variables and secrets are read by name only,
//! never a value, and nothing is ever deployed, paused, changed or deleted.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_apprunner::types::Service as SdkService;
use std::collections::HashMap;

/// The pages read before a list stops.
const PAGES: usize = 100;
/// The pages of operations read: the newest come first.
/// shortcut: older operations are left out; upgrade by paging on demand.
const OPERATION_PAGES: usize = 5;

/// One service, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppService {
    pub name: String,
    pub id: String,
    pub arn: String,
    /// `RUNNING`, `OPERATION_IN_PROGRESS`, `CREATE_FAILED`, `PAUSED`,
    /// `DELETED` or `DELETE_FAILED`.
    pub status: String,
    /// `abc123.us-east-2.awsapprunner.com`, as the console shows it.
    pub domain: String,
    pub created: String,
    pub updated: String,
}

/// One operation on a service.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Operation {
    pub id: String,
    /// `START_DEPLOYMENT`, `CREATE_SERVICE`, `PAUSE_SERVICE`, ...
    pub operation_type: String,
    /// `IN_PROGRESS`, `SUCCEEDED`, `FAILED`, ...
    pub status: String,
    pub started: String,
    pub ended: String,
}

/// One custom domain of a service.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomDomain {
    pub domain: String,
    /// `PENDING_CERTIFICATE_DNS_VALIDATION`, `ACTIVE`, ...
    pub status: String,
    /// The names of its certificate validation records, never a value.
    pub validation_records: Vec<String>,
}

/// The page of one service.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceDetail {
    pub service: AppService,
    /// `Code` or `Image`.
    pub source_type: &'static str,
    /// The repository URL of a code source, or the image identifier.
    pub repository: String,
    pub branch: String,
    pub source_directory: String,
    /// `ECR` or `ECR_PUBLIC`; empty for a code source.
    pub image_repository_type: String,
    /// `API` or `REPOSITORY`; empty for an image source.
    pub configuration_source: String,
    /// `PYTHON_3`, `NODEJS_18`, ...; empty for an image source.
    pub runtime: String,
    pub build_command: String,
    pub start_command: String,
    pub port: String,
    pub auto_deployments: Option<bool>,
    pub cpu: String,
    pub memory: String,
    pub instance_role: String,
    pub health_protocol: String,
    pub health_path: String,
    pub health_interval: Option<i32>,
    pub health_timeout: Option<i32>,
    pub healthy_threshold: Option<i32>,
    pub unhealthy_threshold: Option<i32>,
    pub auto_scaling_name: String,
    pub auto_scaling_revision: Option<i32>,
    pub auto_scaling_arn: String,
    /// `DEFAULT` or `VPC`.
    pub egress_type: String,
    pub vpc_connector: String,
    pub publicly_accessible: Option<bool>,
    /// `IPV4` or `DUAL_STACK`.
    pub ip_address_type: String,
    pub observability: Option<bool>,
    pub observability_arn: String,
    pub kms_key: String,
    pub connection_arn: String,
    pub access_role: String,
    /// Names only, sorted.
    pub environment_variables: Vec<String>,
    /// Names only, sorted.
    pub environment_secrets: Vec<String>,
    /// Newest first.
    pub operations: std::result::Result<Vec<Operation>, String>,
    pub domains: std::result::Result<Vec<CustomDomain>, String>,
    /// Sorted by key.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn row(
    name: &str,
    id: &str,
    arn: &str,
    status: Option<&str>,
    domain: Option<&str>,
    created: Option<&aws_smithy_types::DateTime>,
    updated: Option<&aws_smithy_types::DateTime>,
) -> AppService {
    AppService {
        name: name.to_string(),
        id: id.to_string(),
        arn: arn.to_string(),
        status: text(status),
        domain: text(domain),
        created: utc(created),
        updated: utc(updated),
    }
}

/// The names of a map of variables or secrets, sorted: never a value.
fn names(map: Option<&HashMap<String, String>>) -> Vec<String> {
    let mut names: Vec<String> = map.into_iter().flatten().map(|(k, _)| k.clone()).collect();
    names.sort();
    names
}

/// The ARN of the private ECR repository an image identifier
/// (`<account>.dkr.ecr.<region>.amazonaws.com/<name>:<tag>`) names; none
/// for any other image.
fn ecr_repository(config: &AwsConfig, image: &str) -> Option<String> {
    let (host, path) = image.split_once('/')?;
    let mut parts = host.split('.');
    let account = parts.next().filter(|a| a.len() == 12)?;
    let (dkr, ecr, region) = (parts.next()?, parts.next()?, parts.next()?);
    if dkr != "dkr" || ecr != "ecr" || region.is_empty() {
        return None;
    }
    let name = path.split(['@', ':']).next().filter(|n| !n.is_empty())?;
    Some(format!(
        "arn:{}:ecr:{region}:{account}:repository/{name}",
        crate::arn::partition(config)
    ))
}

fn detail(s: &SdkService) -> ServiceDetail {
    let mut d = ServiceDetail {
        service: row(
            s.service_name(),
            s.service_id(),
            s.service_arn(),
            Some(s.status().as_str()),
            s.service_url(),
            Some(s.created_at()),
            Some(s.updated_at()),
        ),
        source_type: "",
        repository: String::new(),
        branch: String::new(),
        source_directory: String::new(),
        image_repository_type: String::new(),
        configuration_source: String::new(),
        runtime: String::new(),
        build_command: String::new(),
        start_command: String::new(),
        port: String::new(),
        auto_deployments: None,
        cpu: String::new(),
        memory: String::new(),
        instance_role: String::new(),
        health_protocol: String::new(),
        health_path: String::new(),
        health_interval: None,
        health_timeout: None,
        healthy_threshold: None,
        unhealthy_threshold: None,
        auto_scaling_name: String::new(),
        auto_scaling_revision: None,
        auto_scaling_arn: String::new(),
        egress_type: String::new(),
        vpc_connector: String::new(),
        publicly_accessible: None,
        ip_address_type: String::new(),
        observability: None,
        observability_arn: String::new(),
        kms_key: String::new(),
        connection_arn: String::new(),
        access_role: String::new(),
        environment_variables: Vec::new(),
        environment_secrets: Vec::new(),
        operations: Ok(Vec::new()),
        domains: Ok(Vec::new()),
        tags: Ok(Vec::new()),
    };
    if let Some(source) = s.source_configuration() {
        d.auto_deployments = source.auto_deployments_enabled();
        if let Some(auth) = source.authentication_configuration() {
            d.connection_arn = text(auth.connection_arn());
            d.access_role = text(auth.access_role_arn());
        }
        if let Some(code) = source.code_repository() {
            d.source_type = "Code";
            d.repository = code.repository_url().to_string();
            d.branch = text(code.source_code_version().map(|v| v.value()));
            d.source_directory = text(code.source_directory());
            if let Some(config) = code.code_configuration() {
                d.configuration_source = config.configuration_source().as_str().to_string();
                if let Some(v) = config.code_configuration_values() {
                    d.runtime = v.runtime().as_str().to_string();
                    d.build_command = text(v.build_command());
                    d.start_command = text(v.start_command());
                    d.port = text(v.port());
                    d.environment_variables = names(v.runtime_environment_variables());
                    d.environment_secrets = names(v.runtime_environment_secrets());
                }
            }
        }
        if let Some(image) = source.image_repository() {
            d.source_type = "Image";
            d.repository = image.image_identifier().to_string();
            d.image_repository_type = image.image_repository_type().as_str().to_string();
            if let Some(config) = image.image_configuration() {
                d.start_command = text(config.start_command());
                d.port = text(config.port());
                d.environment_variables = names(config.runtime_environment_variables());
                d.environment_secrets = names(config.runtime_environment_secrets());
            }
        }
    }
    if let Some(i) = s.instance_configuration() {
        d.cpu = text(i.cpu());
        d.memory = text(i.memory());
        d.instance_role = text(i.instance_role_arn());
    }
    if let Some(h) = s.health_check_configuration() {
        d.health_protocol = text(h.protocol().map(|p| p.as_str()));
        d.health_path = text(h.path());
        d.health_interval = h.interval();
        d.health_timeout = h.timeout();
        d.healthy_threshold = h.healthy_threshold();
        d.unhealthy_threshold = h.unhealthy_threshold();
    }
    if let Some(a) = s.auto_scaling_configuration_summary() {
        d.auto_scaling_name = text(a.auto_scaling_configuration_name());
        d.auto_scaling_revision = a
            .auto_scaling_configuration_name()
            .map(|_| a.auto_scaling_configuration_revision());
        d.auto_scaling_arn = text(a.auto_scaling_configuration_arn());
    }
    if let Some(n) = s.network_configuration() {
        d.egress_type = text(
            n.egress_configuration()
                .and_then(|e| e.egress_type())
                .map(|t| t.as_str()),
        );
        d.vpc_connector = text(n.egress_configuration().and_then(|e| e.vpc_connector_arn()));
        d.publicly_accessible = n
            .ingress_configuration()
            .map(|i| i.is_publicly_accessible());
        d.ip_address_type = text(n.ip_address_type().map(|t| t.as_str()));
    }
    if let Some(o) = s.observability_configuration() {
        d.observability = Some(o.observability_enabled());
        d.observability_arn = text(o.observability_configuration_arn());
    }
    d.kms_key = text(s.encryption_configuration().map(|e| e.kms_key()));
    d
}

pub struct AppRunnerClient {
    config: AwsConfig,
}

impl AppRunnerClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every service, by name.
    pub async fn list_services(&self) -> Result<Vec<AppService>> {
        let client = self.config.apprunner_client();
        let what = "App Runner ListServices";
        let mut services: Vec<AppService> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client.list_services().set_next_token(token).send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page
                    .service_summary_list()
                    .iter()
                    .map(|s| {
                        row(
                            s.service_name().unwrap_or_default(),
                            s.service_id().unwrap_or_default(),
                            s.service_arn().unwrap_or_default(),
                            s.status().map(|s| s.as_str()),
                            s.service_url(),
                            s.created_at(),
                            s.updated_at(),
                        )
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        services.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.arn.cmp(&b.arn)));
        Ok(services)
    }

    /// The service `arn` alone, with no tab read.
    async fn service(&self, arn: &str) -> Result<ServiceDetail> {
        let call = self
            .config
            .apprunner_client()
            .describe_service()
            .service_arn(arn)
            .send();
        let out = bounded("App Runner DescribeService", call).await?;
        out.service()
            .filter(|s| !s.service_arn().is_empty())
            .map(detail)
            .ok_or_else(|| anyhow!("App Runner service not found or not accessible: {arn}"))
    }

    /// What the service `arn` runs with, by ARN: its ECR repository, its
    /// connection, instance and access roles, VPC connector and KMS key.
    /// Only the service is described.
    pub async fn references(&self, arn: &str) -> Result<Vec<String>> {
        let d = self.service(arn).await?;
        let mut arns = Vec::new();
        if d.image_repository_type == "ECR" {
            arns.extend(ecr_repository(&self.config, &d.repository));
        }
        for linked in [
            &d.connection_arn,
            &d.instance_role,
            &d.access_role,
            &d.vpc_connector,
            &d.kms_key,
        ] {
            if linked.starts_with("arn:") {
                arns.push(linked.clone());
            }
        }
        Ok(arns)
    }

    /// The page of the service `arn`: the service, then its operations,
    /// custom domains and tags at once.
    pub async fn service_details(&self, arn: &str) -> Result<ServiceDetail> {
        let mut d = self.service(arn).await?;
        let (operations, domains, tags) = tokio::join!(
            self.operations(arn),
            self.custom_domains(arn),
            self.tags(arn)
        );
        d.operations = operations;
        d.domains = domains;
        d.tags = tags;
        Ok(d)
    }

    /// The service's operations, newest first: the first
    /// [`OPERATION_PAGES`] pages.
    async fn operations(&self, arn: &str) -> std::result::Result<Vec<Operation>, String> {
        let client = self.config.apprunner_client();
        let mut rows = Vec::new();
        let mut token = None;
        for _ in 0..OPERATION_PAGES {
            let call = client
                .list_operations()
                .service_arn(arn)
                .set_next_token(token.take())
                .send();
            let page = section("App Runner ListOperations", call).await?;
            rows.extend(page.operation_summary_list().iter().map(|o| {
                let row = Operation {
                    id: text(o.id()),
                    operation_type: text(o.r#type().map(|t| t.as_str())),
                    status: text(o.status().map(|s| s.as_str())),
                    started: utc(o.started_at()),
                    ended: utc(o.ended_at()),
                };
                (o.started_at().map(|t| t.as_nanos()), row)
            }));
            token = page
                .next_token()
                .filter(|t| !t.is_empty())
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        rows.sort_by_key(|a| std::cmp::Reverse(a.0));
        Ok(rows.into_iter().map(|(_, o)| o).collect())
    }

    /// The custom domains of the service, by name, with the names of their
    /// certificate validation records.
    async fn custom_domains(&self, arn: &str) -> std::result::Result<Vec<CustomDomain>, String> {
        let client = self.config.apprunner_client();
        let what = "App Runner DescribeCustomDomains";
        let mut domains: Vec<CustomDomain> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .describe_custom_domains()
                .service_arn(arn)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .custom_domains()
                    .iter()
                    .map(|d| CustomDomain {
                        domain: d.domain_name().to_string(),
                        status: d.status().as_str().to_string(),
                        validation_records: d
                            .certificate_validation_records()
                            .iter()
                            .filter_map(|r| r.name())
                            .map(str::to_string)
                            .collect(),
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        domains.sort_by(|a, b| a.domain.cmp(&b.domain));
        Ok(domains)
    }

    async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let call = self
            .config
            .apprunner_client()
            .list_tags_for_resource()
            .resource_arn(arn)
            .send();
        let out = section("App Runner ListTagsForResource", call).await?;
        Ok(crate::tags::sorted(
            out.tags().iter().map(|t| (t.key(), t.value())),
        ))
    }
}

#[cfg(test)]
mod tests;
