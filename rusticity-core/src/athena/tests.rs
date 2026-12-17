use crate::athena::QueryRun;
use crate::config::AwsConfig;
use crate::AthenaClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const PRIMARY: &str = "arn:aws:athena:us-east-2:123456789012:workgroup/primary";

fn workgroups(body: &str) -> String {
    if body.contains("NextToken=t2") {
        r#"{"WorkGroups":[{"Name":"analytics","State":"DISABLED","Description":"BI",
"CreationTime":1700000100,"EngineVersion":{"SelectedEngineVersion":"AUTO","EffectiveEngineVersion":"Athena engine version 3"}}]}"#
            .into()
    } else {
        r#"{"WorkGroups":[{"Name":"primary","State":"ENABLED","CreationTime":1700000000,
"EngineVersion":{"SelectedEngineVersion":"Athena engine version 2"},
"IdentityCenterApplicationArn":"arn:aws:sso::123456789012:application/ssoins-1/apl-1"}],"NextToken":"t2"}"#
            .into()
    }
}

fn work_group() -> String {
    r#"{"WorkGroup":{"Name":"primary","State":"ENABLED","Description":"Default","CreationTime":1700000000,
"Configuration":{"ResultConfiguration":{"OutputLocation":"s3://athena-results/primary/","ExpectedBucketOwner":"123456789012",
 "AclConfiguration":{"S3AclOption":"BUCKET_OWNER_FULL_CONTROL"},
 "EncryptionConfiguration":{"EncryptionOption":"SSE_KMS","KmsKey":"arn:aws:kms:us-east-2:123456789012:key/k1"}},
 "EnforceWorkGroupConfiguration":true,
 "ManagedQueryResultsConfiguration":{"Enabled":true,"EncryptionConfiguration":{"KmsKey":"arn:aws:kms:us-east-2:123456789012:key/m1"}},
 "CustomerContentEncryptionConfiguration":{"KmsKey":"arn:aws:kms:us-east-2:123456789012:key/c1"},
 "EnableMinimumEncryptionConfiguration":true,
 "MonitoringConfiguration":{"CloudWatchLoggingConfiguration":{"Enabled":true},"ManagedLoggingConfiguration":{"Enabled":false}},"PublishCloudWatchMetricsEnabled":false,"BytesScannedCutoffPerQuery":10737418240,
 "RequesterPaysEnabled":false,"EngineVersion":{"SelectedEngineVersion":"AUTO","EffectiveEngineVersion":"Athena engine version 3"}}}}"#
        .into()
}

fn executions() -> String {
    r#"{"QueryExecutions":[
 {"QueryExecutionId":"q-old","Query":"SELECT secret FROM t","StatementType":"DML",
  "QueryExecutionContext":{"Database":"sales","Catalog":"AwsDataCatalog"},
  "Status":{"State":"SUCCEEDED","SubmissionDateTime":1700000000,"CompletionDateTime":1700000002},
  "ResultConfiguration":{"OutputLocation":"s3://athena-results/primary/q-old.csv"},
  "EngineVersion":{"EffectiveEngineVersion":"Athena engine version 3"},
  "Statistics":{"TotalExecutionTimeInMillis":1250,"DataScannedInBytes":2048,
   "QueryQueueTimeInMillis":10,"QueryPlanningTimeInMillis":20,"ServiceProcessingTimeInMillis":30,
   "DpuCount":4.0,"DpuConsumedInMillis":500,"ResultReuseInformation":{"ReusedPreviousResult":false}}},
 {"QueryExecutionId":"q-new","Query":"DROP TABLE t","StatementType":"DDL",
  "Status":{"State":"FAILED","SubmissionDateTime":1700000600,"StateChangeReason":"line 1: secret"}}
],"UnprocessedQueryExecutionIds":[]}"#
        .into()
}

fn denied(operation: &str) -> (u16, String) {
    (
        400,
        format!(
            r#"{{"__type":"AccessDeniedException","Message":"User is not authorized to perform: athena:{operation}"}}"#
        ),
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "ListWorkGroups" => (200, workgroups(body)),
        "GetWorkGroup" => (200, work_group()),
        "ListQueryExecutions" => (
            200,
            r#"{"QueryExecutionIds":["q-old","q-new"],"NextToken":"more"}"#.into(),
        ),
        "BatchGetQueryExecution" => (200, executions()),
        "ListNamedQueries" => (200, r#"{"NamedQueryIds":["n2","n1"]}"#.into()),
        "BatchGetNamedQuery" => (
            200,
            r#"{"NamedQueries":[{"NamedQueryId":"n2","Name":"b-report","Database":"sales","QueryString":"SELECT secret"},
 {"NamedQueryId":"n1","Name":"a-daily","Description":"Daily","Database":"ops","QueryString":"SELECT 1"}]}"#
                .into(),
        ),
        "ListTagsForResource" => (
            200,
            r#"{"Tags":[{"Key":"team","Value":"bi"},{"Key":"app","Value":"shop"}]}"#.into(),
        ),
        other => denied(other),
    }
}

type Respond = fn(&str, &str) -> (u16, String);

/// A client in us-east-2 of account 123456789012 that answers each
/// operation with `respond`, given its path, query and body; it records
/// each call as `operation path query body`.
fn client(respond: Respond) -> (AthenaClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request
            .uri()
            .to_string()
            .replace("%3A", ":")
            .replace("%2F", "/");
        let path = uri.split("amazonaws.com").nth(1).unwrap_or_default();
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        // REST JSON: the operation is the method and path.
        let operation = match (request.method().as_str(), path) {
            ("GET", "/workgroups") => "ListWorkGroups",
            ("GET", p) if p.starts_with("/workgroups/") => "GetWorkGroup",
            ("GET", "/query-executions") => "ListQueryExecutions",
            ("POST", "/batch-get-query-executions") => "BatchGetQueryExecution",
            ("GET", p) if p.contains("named") => "ListNamedQueries",
            ("POST", p) if p.contains("named") => "BatchGetNamedQuery",
            ("GET", p) if p.starts_with("/tags/") => "ListTagsForResource",
            _ => "",
        }
        .to_string();
        let sent = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        let body = format!("{path} {query} {sent}");
        log.lock().unwrap().push(format!("{operation} {body}"));
        let (status, answer) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-2"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "123456789012");
    (AthenaClient::new(config), seen)
}

#[tokio::test]
async fn workgroups_are_every_page_by_name() {
    let (athena, seen) = client(answer);
    let workgroups = athena.list_workgroups().await.unwrap();
    let names: Vec<&str> = workgroups.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["analytics", "primary"]);
    let (analytics, primary) = (&workgroups[0], &workgroups[1]);
    assert_eq!(analytics.state, "DISABLED");
    assert_eq!(analytics.description, "BI");
    assert_eq!(
        analytics.engine_version, "Athena engine version 3",
        "the one in effect"
    );
    assert_eq!(
        primary.engine_version, "Athena engine version 2",
        "else the one chosen"
    );
    assert_eq!(primary.created, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(primary.arn, PRIMARY);
    assert!(primary.identity_center_application_arn.contains("apl-1"));
    assert_eq!(analytics.identity_center_application_arn, "");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
}

#[tokio::test]
async fn a_page_reads_its_settings_and_each_tab_its_queries_and_tags() {
    let (athena, seen) = client(answer);
    let mut detail = athena.workgroup_details("primary").await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the workgroup alone");
    assert_eq!(
        (&detail.queries, &detail.saved, &detail.tags),
        (&None, &None, &None),
        "each read by its tab"
    );
    detail.set_queries(athena.queries_page("primary", None).await);
    detail.saved = Some(athena.saved_queries("primary").await);
    detail.tags = Some(athena.tags(&athena.arn("primary")).await);
    assert_eq!(detail.workgroup.description, "Default");
    assert_eq!(detail.workgroup.engine_version, "Athena engine version 3");
    assert_eq!(
        detail.settings.output_location,
        "s3://athena-results/primary/"
    );
    assert_eq!(detail.settings.encryption, "SSE_KMS");
    assert_eq!(
        detail.settings.kms_key,
        "arn:aws:kms:us-east-2:123456789012:key/k1"
    );
    assert_eq!(detail.settings.enforce, Some(true));
    assert_eq!(detail.settings.metrics, Some(false));
    assert_eq!(detail.settings.scan_limit, Some(10737418240));
    let s = &detail.settings;
    assert_eq!(s.expected_bucket_owner, "123456789012");
    assert_eq!(s.bucket_owner_full_control, Some(true));
    assert_eq!(s.managed_results, Some(true));
    assert!(s.managed_results_kms_key.ends_with("key/m1"));
    assert!(s.content_kms_key.ends_with("key/c1"));
    assert_eq!(s.minimum_encryption, Some(true));
    assert_eq!(
        (s.cloudwatch_logs, s.managed_logs),
        (Some(true), Some(false))
    );
    let queries = detail.queries.clone().unwrap().unwrap();
    assert_eq!(
        queries,
        [
            QueryRun {
                id: "q-new".into(),
                state: "FAILED".into(),
                statement_type: "DDL".into(),
                submitted: "2023-11-14 22:23:20 (UTC)".into(),
                ..Default::default()
            },
            QueryRun {
                id: "q-old".into(),
                state: "SUCCEEDED".into(),
                statement_type: "DML".into(),
                database: "sales".into(),
                submitted: "2023-11-14 22:13:20 (UTC)".into(),
                run_time_ms: Some(1250),
                data_scanned: Some(2048),
                catalog: "AwsDataCatalog".into(),
                completed: "2023-11-14 22:13:22 (UTC)".into(),
                queue_time_ms: Some(10),
                planning_time_ms: Some(20),
                processing_time_ms: Some(30),
                dpu_count: "4".into(),
                dpu_consumed_ms: Some(500),
                output_location: "s3://athena-results/primary/q-old.csv".into(),
                engine_version: "Athena engine version 3".into(),
                result_reused: Some(false),
            },
        ],
        "latest first"
    );
    assert!(
        !format!("{detail:?}").contains("secret"),
        "never a query's text or error"
    );
    let saved: Vec<_> = detail
        .saved
        .clone()
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|q| (q.id, q.name, q.description, q.database))
        .collect();
    assert_eq!(
        saved,
        [
            ("n1".into(), "a-daily".into(), "Daily".into(), "ops".into()),
            (
                "n2".into(),
                "b-report".into(),
                String::new(),
                "sales".into()
            ),
        ],
        "by name"
    );
    let tags = vec![("app".into(), "shop".into()), ("team".into(), "bi".into())];
    assert_eq!(detail.tags, Some(Ok(tags)));
    let seen = seen.lock().unwrap().clone();
    let tags = seen
        .iter()
        .find(|c| c.starts_with("ListTagsForResource"))
        .unwrap();
    assert!(tags.contains(PRIMARY), "{tags}");
    let listed = seen
        .iter()
        .filter(|c| c.starts_with("ListQueryExecutions"))
        .count();
    assert_eq!(listed, 1, "one page of recent queries: {seen:?}");
    assert!(
        seen.iter()
            .all(|c| !c.starts_with("Start") && !c.starts_with("GetQueryResults")),
        "read-only, no results: {seen:?}"
    );
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_denied_read_fails_it() {
    let (athena, seen) = client(|operation, body| match operation {
        "ListQueryExecutions" | "ListTagsForResource" | "ListNamedQueries" => denied(operation),
        _ => answer(operation, body),
    });
    let mut detail = athena.workgroup_details("primary").await.unwrap();
    assert_eq!(
        (&detail.queries, &detail.saved, &detail.tags),
        (&None, &None, &None),
        "each read by its tab"
    );
    detail.set_queries(athena.queries_page("primary", None).await);
    detail.saved = Some(athena.saved_queries("primary").await);
    detail.tags = Some(athena.tags(&athena.arn("primary")).await);
    assert!(detail
        .saved
        .unwrap()
        .unwrap_err()
        .starts_with("Athena ListNamedQueries"));
    assert_eq!(
        detail.settings.output_location, "s3://athena-results/primary/",
        "the rest stays"
    );
    let error = detail.queries.unwrap().unwrap_err();
    assert!(error.starts_with("Athena ListQueryExecutions"), "{error}");
    let error = detail.tags.unwrap().unwrap_err();
    assert!(error.starts_with("Athena ListTagsForResource"), "{error}");
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter()
            .all(|c| !c.starts_with("BatchGetQueryExecution")),
        "{seen:?}"
    );

    let (athena, _) = client(|operation, _| denied(operation));
    let error = athena.list_workgroups().await.unwrap_err().to_string();
    assert!(
        error.starts_with("Athena ListWorkGroups") && error.contains("not authorized"),
        "{error}"
    );
    let error = athena
        .workgroup_details("primary")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("Athena GetWorkGroup"), "{error}");
}

#[tokio::test]
async fn a_workgroup_with_no_queries_reads_no_batch_and_a_missing_one_is_not_found() {
    let (athena, seen) = client(|operation, body| match operation {
        "ListQueryExecutions" => (200, r#"{"QueryExecutionIds":[]}"#.into()),
        _ => answer(operation, body),
    });
    let mut detail = athena.workgroup_details("primary").await.unwrap();
    detail.set_queries(athena.queries_page("primary", None).await);
    assert_eq!(detail.queries, Some(Ok(vec![])));
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter()
            .all(|c| !c.starts_with("BatchGetQueryExecution")),
        "{seen:?}"
    );

    let (athena, _) = client(|operation, body| match operation {
        "GetWorkGroup" => (200, r#"{"WorkGroup":{}}"#.into()),
        _ => answer(operation, body),
    });
    let error = athena
        .workgroup_details("gone")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not found or not accessible: gone"),
        "{error}"
    );
}
