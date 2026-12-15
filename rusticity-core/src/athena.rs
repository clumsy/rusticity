//! Read-only Amazon Athena workgroups, as the console Workgroups list and
//! workgroup page show them: ListWorkGroups, every page; then GetWorkGroup
//! for one, with its recent queries (ListQueryExecutions, then
//! BatchGetQueryExecution) and its tags (ListTagsForResource), each failing
//! on its own. No query text or result is ever read, and nothing runs.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::{every_page, split_page, Page};
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_athena::types::{EngineVersion, QueryExecution};

/// The most workgroups one ListWorkGroups call returns.
const PAGE_SIZE: i32 = 50;
/// The pages read before a list stops.
const PAGES: usize = 100;
/// The recent queries a workgroup page shows: one ListQueryExecutions page,
/// one BatchGetQueryExecution call.
const RECENT: i32 = 50;

/// One workgroup, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Workgroup {
    pub name: String,
    /// Built from the Region, account and name: the API names none.
    pub arn: String,
    /// `ENABLED` or `DISABLED`.
    pub state: String,
    pub description: String,
    /// `Athena engine version 3`; the one in effect, else the one chosen.
    pub engine_version: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub identity_center_application_arn: String,
}

/// One recent query of a workgroup, without its text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryRun {
    pub id: String,
    /// `QUEUED`, `RUNNING`, `SUCCEEDED`, `FAILED` or `CANCELLED`.
    pub state: String,
    /// `DDL`, `DML` or `UTILITY`.
    pub statement_type: String,
    pub database: String,
    pub submitted: String,
    pub run_time_ms: Option<i64>,
    pub data_scanned: Option<i64>,
    pub catalog: String,
    pub completed: String,
    pub queue_time_ms: Option<i64>,
    pub planning_time_ms: Option<i64>,
    pub processing_time_ms: Option<i64>,
    /// As AWS counts it, such as `4` or `0.5`; empty when not returned.
    pub dpu_count: String,
    pub dpu_consumed_ms: Option<i64>,
    pub output_location: String,
    pub engine_version: String,
    /// The result of an earlier run was used.
    pub result_reused: Option<bool>,
}

/// One saved query of a workgroup. Its text is never kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedQuery {
    pub id: String,
    pub name: String,
    pub description: String,
    pub database: String,
}

/// The settings of one workgroup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkgroupSettings {
    /// The S3 location results go to.
    pub output_location: String,
    /// `SSE_S3`, `SSE_KMS` or `CSE_KMS`; empty when off.
    pub encryption: String,
    pub kms_key: String,
    /// Its settings override each client's.
    pub enforce: Option<bool>,
    pub metrics: Option<bool>,
    pub requester_pays: Option<bool>,
    /// Bytes a query may scan before it is cancelled.
    pub scan_limit: Option<i64>,
    /// The IAM role Spark calculations run with.
    pub execution_role: String,
    pub expected_bucket_owner: String,
    /// The bucket owner gets full control of the results; none when the
    /// workgroup sets no ACL.
    pub bucket_owner_full_control: Option<bool>,
    pub managed_results: Option<bool>,
    pub managed_results_kms_key: String,
    pub content_kms_key: String,
    pub minimum_encryption: Option<bool>,
    pub cloudwatch_logs: Option<bool>,
    pub managed_logs: Option<bool>,
}

/// The page of one workgroup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkgroupDetail {
    pub workgroup: Workgroup,
    pub settings: WorkgroupSettings,
    /// Latest first; the error alone when a read failed.
    pub queries: std::result::Result<Vec<QueryRun>, String>,
    /// The token of the next page of `queries`, when more remain.
    pub queries_next: Option<String>,
    /// By name; the error alone when a read failed.
    pub saved: std::result::Result<Vec<SavedQuery>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn engine(version: Option<&EngineVersion>) -> String {
    text(version.and_then(|v| {
        v.effective_engine_version()
            .filter(|e| !e.is_empty())
            .or(v.selected_engine_version())
    }))
}

impl QueryRun {
    fn from_sdk(q: &QueryExecution) -> Self {
        let status = q.status();
        let statistics = q.statistics();
        Self {
            id: text(q.query_execution_id()),
            state: text(status.and_then(|s| s.state()).map(|s| s.as_str())),
            statement_type: text(q.statement_type().map(|s| s.as_str())),
            database: text(q.query_execution_context().and_then(|c| c.database())),
            submitted: crate::time::utc(status.and_then(|s| s.submission_date_time())),
            run_time_ms: statistics.and_then(|s| s.total_execution_time_in_millis()),
            data_scanned: statistics.and_then(|s| s.data_scanned_in_bytes()),
            catalog: text(q.query_execution_context().and_then(|c| c.catalog())),
            completed: crate::time::utc(status.and_then(|s| s.completion_date_time())),
            queue_time_ms: statistics.and_then(|s| s.query_queue_time_in_millis()),
            planning_time_ms: statistics.and_then(|s| s.query_planning_time_in_millis()),
            processing_time_ms: statistics.and_then(|s| s.service_processing_time_in_millis()),
            dpu_count: statistics
                .and_then(|s| s.dpu_count())
                .map(|n| n.to_string())
                .unwrap_or_default(),
            dpu_consumed_ms: statistics.and_then(|s| s.dpu_consumed_in_millis()),
            output_location: text(q.result_configuration().and_then(|r| r.output_location())),
            engine_version: engine(q.engine_version()),
            result_reused: statistics
                .and_then(|s| s.result_reuse_information())
                .map(|r| r.reused_previous_result()),
        }
    }
}

pub struct AthenaClient {
    config: AwsConfig,
}

impl AthenaClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    fn arn(&self, name: &str) -> String {
        crate::arn::regional(&self.config, "athena", &format!("workgroup/{name}"))
    }

    /// Every workgroup of the Region, by name.
    pub async fn list_workgroups(&self) -> Result<Vec<Workgroup>> {
        let client = self.config.athena_client();
        let what = "Athena ListWorkGroups";
        let mut workgroups: Vec<Workgroup> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client
                .list_work_groups()
                .max_results(PAGE_SIZE)
                .set_next_token(token)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page
                    .work_groups()
                    .iter()
                    .map(|w| {
                        let name = text(w.name());
                        Workgroup {
                            arn: self.arn(&name),
                            name,
                            state: text(w.state().map(|s| s.as_str())),
                            description: text(w.description()),
                            engine_version: engine(w.engine_version()),
                            created: crate::time::utc(w.creation_time()),
                            identity_center_application_arn: text(
                                w.identity_center_application_arn(),
                            ),
                        }
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        workgroups.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(workgroups)
    }

    /// One page of the queries of the workgroup `name`, latest first, from
    /// `token`.
    pub async fn queries_page(
        &self,
        name: &str,
        token: Option<String>,
    ) -> std::result::Result<Page<QueryRun>, String> {
        let client = self.config.athena_client();
        let call = client
            .list_query_executions()
            .work_group(name)
            .max_results(RECENT)
            .set_next_token(token)
            .send();
        let listed = section("Athena ListQueryExecutions", call).await?;
        let next = listed.next_token().map(str::to_string);
        let ids = listed.query_execution_ids().to_vec();
        if ids.is_empty() {
            return Ok((Vec::new(), next));
        }
        let call = client
            .batch_get_query_execution()
            .set_query_execution_ids(Some(ids))
            .send();
        let out = section("Athena BatchGetQueryExecution", call).await?;
        let mut runs: Vec<QueryRun> = out
            .query_executions()
            .iter()
            .map(QueryRun::from_sdk)
            .collect();
        // `2024-01-02 03:04:05 (UTC)` sorts as its time.
        runs.sort_by(|a, b| b.submitted.cmp(&a.submitted));
        Ok((runs, next))
    }

    /// Its saved queries by name: ListNamedQueries, then BatchGetNamedQuery
    /// for their names. The query text is dropped on arrival.
    async fn saved_queries(&self, name: &str) -> std::result::Result<Vec<SavedQuery>, String> {
        let client = self.config.athena_client();
        let what = "Athena ListNamedQueries";
        let ids: Vec<String> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_named_queries()
                .work_group(name)
                .max_results(PAGE_SIZE)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let ids = page.named_query_ids().to_vec();
                Ok((ids, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        let mut saved = Vec::new();
        // BatchGetNamedQuery takes 50 IDs at most.
        for chunk in ids.chunks(50) {
            let call = client
                .batch_get_named_query()
                .set_named_query_ids(Some(chunk.to_vec()))
                .send();
            let out = section("Athena BatchGetNamedQuery", call).await?;
            saved.extend(out.named_queries().iter().map(|q| SavedQuery {
                id: text(q.named_query_id()),
                name: q.name().to_string(),
                description: text(q.description()),
                database: q.database().to_string(),
            }));
        }
        saved.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(saved)
    }

    async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        if arn.is_empty() {
            return Err("Athena ListTagsForResource: the account is unknown".into());
        }
        let client = self.config.athena_client();
        let what = "Athena ListTagsForResource";
        let tags: Vec<(String, String)> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_tags_for_resource()
                .resource_arn(arn)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let tags = page
                    .tags()
                    .iter()
                    .map(|t| (text(t.key()), text(t.value())))
                    .collect();
                Ok((tags, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        Ok(crate::tags::sorted(tags.iter().map(|(k, v)| (k, v))))
    }

    /// The workgroup `name` and its settings, read fresh.
    pub async fn workgroup(&self, name: &str) -> Result<(Workgroup, WorkgroupSettings)> {
        let call = self
            .config
            .athena_client()
            .get_work_group()
            .work_group(name)
            .send();
        let out = bounded("Athena GetWorkGroup", call).await?;
        let w = out
            .work_group()
            .filter(|w| !w.name().is_empty())
            .ok_or_else(|| anyhow!("Athena workgroup not found or not accessible: {name}"))?;
        let configuration = w.configuration();
        let results = configuration.and_then(|c| c.result_configuration());
        let encryption = results.and_then(|r| r.encryption_configuration());
        let managed = configuration.and_then(|c| c.managed_query_results_configuration());
        let monitoring = configuration.and_then(|c| c.monitoring_configuration());
        let workgroup = Workgroup {
            name: w.name().to_string(),
            arn: self.arn(name),
            state: text(w.state().map(|s| s.as_str())),
            description: text(w.description()),
            engine_version: engine(configuration.and_then(|c| c.engine_version())),
            created: crate::time::utc(w.creation_time()),
            identity_center_application_arn: text(w.identity_center_application_arn()),
        };
        let settings = WorkgroupSettings {
            output_location: text(results.and_then(|r| r.output_location())),
            encryption: text(encryption.map(|e| e.encryption_option().as_str())),
            kms_key: text(encryption.and_then(|e| e.kms_key())),
            enforce: configuration.and_then(|c| c.enforce_work_group_configuration()),
            metrics: configuration.and_then(|c| c.publish_cloud_watch_metrics_enabled()),
            requester_pays: configuration.and_then(|c| c.requester_pays_enabled()),
            scan_limit: configuration.and_then(|c| c.bytes_scanned_cutoff_per_query()),
            execution_role: text(configuration.and_then(|c| c.execution_role())),
            expected_bucket_owner: text(results.and_then(|r| r.expected_bucket_owner())),
            bucket_owner_full_control: results.and_then(|r| r.acl_configuration()).map(|a| {
                matches!(
                    a.s3_acl_option(),
                    aws_sdk_athena::types::S3AclOption::BucketOwnerFullControl
                )
            }),
            managed_results: managed.map(|m| m.enabled()),
            managed_results_kms_key: text(
                managed
                    .and_then(|m| m.encryption_configuration())
                    .map(|e| e.kms_key()),
            ),
            content_kms_key: text(
                configuration
                    .and_then(|c| c.customer_content_encryption_configuration())
                    .map(|e| e.kms_key()),
            ),
            minimum_encryption: configuration
                .and_then(|c| c.enable_minimum_encryption_configuration()),
            cloudwatch_logs: monitoring
                .and_then(|m| m.cloud_watch_logging_configuration())
                .map(|c| c.enabled()),
            managed_logs: monitoring
                .and_then(|m| m.managed_logging_configuration())
                .map(|c| c.enabled()),
        };
        Ok((workgroup, settings))
    }

    /// The page of the workgroup `name`: the workgroup, its recent queries
    /// and its tags at once.
    pub async fn workgroup_details(&self, name: &str) -> Result<WorkgroupDetail> {
        let arn = self.arn(name);
        let (read, queries, saved, tags) = tokio::join!(
            self.workgroup(name),
            self.queries_page(name, None),
            self.saved_queries(name),
            self.tags(&arn)
        );
        let (workgroup, settings) = read?;
        let (queries, queries_next) = split_page(queries);
        Ok(WorkgroupDetail {
            workgroup,
            settings,
            queries,
            queries_next,
            saved,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
