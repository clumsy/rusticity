use super::{elapsed, BootstrapAction, Cluster, InstanceGroup, Step};
use crate::config::AwsConfig;
use crate::EmrClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ID: &str = "j-WEB";
const ARN: &str = "arn:aws:elasticmapreduce:us-east-2:999999999999:cluster/j-WEB";

fn web() -> String {
    format!(
        r#"{{"Id":"{ID}","Name":"web","ClusterArn":"{ARN}","NormalizedInstanceHours":48,
"Status":{{"State":"WAITING","StateChangeReason":{{"Code":"ALL_STEPS_COMPLETED","Message":"Steps done"}},
"Timeline":{{"CreationDateTime":1700000000,"ReadyDateTime":1700000600,"EndDateTime":1700004200}}}},
"InstanceCollectionType":"INSTANCE_GROUP","LogUri":"s3n://emr-logs/web/","ReleaseLabel":"emr-7.1.0",
"AutoTerminate":false,"TerminationProtected":true,"StepConcurrencyLevel":2,
"Applications":[{{"Name":"Hadoop","Version":"3.3.6"}},{{"Name":"Spark"}}],
"ServiceRole":"EMR_DefaultRole","MasterPublicDnsName":"ec2-1.compute.amazonaws.com","SecurityConfiguration":"sec",
"Ec2InstanceAttributes":{{"Ec2SubnetId":"subnet-a","IamInstanceProfile":"EMR_EC2_DefaultRole",
"EmrManagedMasterSecurityGroup":"sg-m","EmrManagedSlaveSecurityGroup":"sg-s","ServiceAccessSecurityGroup":"sg-a",
"AdditionalMasterSecurityGroups":["sg-m2"],"AdditionalSlaveSecurityGroups":[]}},
"Tags":[{{"Key":"team","Value":"web"}},{{"Key":"env","Value":"prod"}}]}}"#
    )
}

fn old() -> &'static str {
    r#"{"Id":"j-OLD","Name":"old","ClusterArn":"arn:aws:elasticmapreduce:us-east-2:999999999999:cluster/j-OLD",
"Status":{"State":"TERMINATED","Timeline":{"CreationDateTime":1690000000}}}"#
}

fn denied(operation: &str) -> (u16, String) {
    (
        400,
        format!(
            r#"{{"__type":"AccessDeniedException","message":"not allowed: elasticmapreduce:{operation}"}}"#
        ),
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "ListClusters" if body.contains("m2") => {
            (200, format!(r#"{{"Clusters":[{}]}}"#, old()))
        }
        "ListClusters" => (
            200,
            format!(r#"{{"Clusters":[{}],"Marker":"m2"}}"#, web()),
        ),
        "DescribeCluster" => (200, format!(r#"{{"Cluster":{}}}"#, web())),
        "GetAutoTerminationPolicy" => (200, r#"{"AutoTerminationPolicy":{"IdleTimeout":3600}}"#.into()),
        "ListInstanceGroups" => (
            200,
            r#"{"InstanceGroups":[
{"Id":"ig-1","Name":"Primary","Market":"ON_DEMAND","InstanceGroupType":"MASTER","InstanceType":"m5.xlarge","RequestedInstanceCount":1,"RunningInstanceCount":1,"Status":{"State":"RUNNING"}},
{"Id":"ig-2","Name":"Core","Market":"SPOT","InstanceGroupType":"CORE","InstanceType":"m5.2xlarge","RequestedInstanceCount":4,"RunningInstanceCount":3,"Status":{"State":"RESIZING"}}]}"#
                .into(),
        ),
        "ListInstanceFleets" => (
            200,
            r#"{"InstanceFleets":[{"Id":"if-1","Name":"Core","InstanceFleetType":"CORE","TargetOnDemandCapacity":2,"TargetSpotCapacity":4,
"ProvisionedOnDemandCapacity":2,"ProvisionedSpotCapacity":1,"Status":{"State":"RUNNING"},
"InstanceTypeSpecifications":[{"InstanceType":"m5.xlarge"},{"InstanceType":"c5.xlarge"}]}]}"#
                .into(),
        ),
        "ListSteps" if body.contains("s2") => (
            200,
            r#"{"Steps":[{"Id":"s-1","Name":"first","ActionOnFailure":"CONTINUE","Status":{"State":"COMPLETED",
"Timeline":{"CreationDateTime":1700000000,"StartDateTime":1700000100,"EndDateTime":1700000220}},
"Config":{"Args":["--secret","hunter2"]}}]}"#
                .into(),
        ),
        "ListSteps" => (
            200,
            r#"{"Steps":[{"Id":"s-2","Name":"second","ActionOnFailure":"TERMINATE_CLUSTER","Status":{"State":"PENDING"}}],"Marker":"s2"}"#
                .into(),
        ),
        "ListBootstrapActions" => (
            200,
            r#"{"BootstrapActions":[{"Name":"install","ScriptPath":"s3://scripts/install.sh","Args":["-v","1"]}]}"#
                .into(),
        ),
        other => denied(other),
    }
}

type Respond = fn(&str, &str) -> (u16, String);

fn client(respond: Respond) -> (EmrClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("ElasticMapReduce."))
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "999999999999");
    (EmrClient::new(config), seen)
}

#[test]
fn elapsed_runs_to_the_end_or_to_now_and_needs_a_start() {
    assert_eq!(elapsed(Some(100), Some(160), 999), Some(60));
    assert_eq!(elapsed(Some(100), None, 130), Some(30));
    assert_eq!(elapsed(Some(100), Some(50), 999), Some(0));
    assert_eq!(elapsed(None, Some(50), 999), None);
}

#[tokio::test]
async fn clusters_are_every_page_in_the_order_the_api_returns_them() {
    let (emr, seen) = client(answer);
    let clusters = emr.list_clusters().await.unwrap();
    assert_eq!(
        clusters[0],
        Cluster {
            name: "web".into(),
            id: ID.into(),
            arn: ARN.into(),
            state: "WAITING".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
            elapsed_seconds: Some(3600),
            normalized_instance_hours: Some(48),
        }
    );
    assert_eq!(clusters[1].id, "j-OLD");
    assert_eq!(clusters[1].elapsed_seconds, None, "never ready");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn clusters_stop_at_ten_pages_and_keep_what_they_read() {
    let (emr, seen) = client(|operation, _| match operation {
        "ListClusters" => {
            let n = 1 + (rand_marker() % 1_000_000);
            (
                200,
                format!(r#"{{"Clusters":[{}],"Marker":"m{n}"}}"#, old()),
            )
        }
        other => denied(other),
    });
    let clusters = emr.list_clusters().await.unwrap();
    assert_eq!(clusters.len(), 10);
    assert_eq!(seen.lock().unwrap().len(), 10);
}

/// A new marker for each call.
fn rand_marker() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::SeqCst)
}

#[tokio::test]
async fn a_page_reads_the_cluster_and_each_tab_reads_on_its_own() {
    let (emr, seen) = client(answer);
    let d = emr.cluster_details(ID).await.unwrap();
    assert_eq!(
        (&d.instances, &d.steps, &d.bootstrap_actions),
        (&None, &None, &None),
        "no tab is read with the page"
    );
    let page_calls: Vec<String> = seen.lock().unwrap().clone();
    assert!(
        page_calls.iter().all(|c| !c.starts_with("List")),
        "{page_calls:?}"
    );
    assert_eq!(d.cluster.name, "web");
    assert_eq!(d.state_reason, "ALL_STEPS_COMPLETED: Steps done");
    assert_eq!(d.release_label, "emr-7.1.0");
    assert_eq!(d.applications, ["Hadoop 3.3.6", "Spark"]);
    assert_eq!(d.auto_terminate, Some(false));
    assert_eq!(d.termination_protected, Some(true));
    assert_eq!(d.step_concurrency, Some(2));
    assert_eq!(d.log_uri, "s3n://emr-logs/web/");
    assert_eq!(d.service_role, "EMR_DefaultRole");
    assert_eq!(d.instance_profile, "EMR_EC2_DefaultRole");
    assert_eq!(d.subnet, "subnet-a");
    assert_eq!(
        (
            d.primary_security_group.as_str(),
            d.core_security_group.as_str(),
            d.service_access_security_group.as_str()
        ),
        ("sg-m", "sg-s", "sg-a")
    );
    assert_eq!(d.additional_primary_security_groups, ["sg-m2"]);
    assert_eq!(d.primary_public_dns, "ec2-1.compute.amazonaws.com");
    assert_eq!(d.security_configuration, "sec");
    assert_eq!(
        d.tags,
        [
            ("env".to_string(), "prod".to_string()),
            ("team".to_string(), "web".to_string())
        ]
    );
    assert_eq!(d.idle_timeout, Ok(Some(3600)));
    assert!(!EmrClient::fleets(&d));
    assert_eq!(
        emr.instances(ID, false).await.unwrap()[1],
        InstanceGroup {
            name: "Core".into(),
            node_type: "Core".into(),
            market: "Spot".into(),
            instance_type: "m5.2xlarge".into(),
            requested: Some(4),
            running: Some(3),
            state: "RESIZING".into(),
        }
    );
    let steps = emr.steps(ID).await.unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].name, "second", "as the API returns them");
    assert_eq!(
        steps[1],
        Step {
            name: "first".into(),
            state: "COMPLETED".into(),
            action_on_failure: "CONTINUE".into(),
            start: "2023-11-14 22:15:00 (UTC)".into(),
            end: "2023-11-14 22:17:00 (UTC)".into(),
            elapsed_seconds: Some(120),
        }
    );
    assert_eq!(
        emr.bootstrap_actions(ID).await.unwrap(),
        [BootstrapAction {
            name: "install".into(),
            script_path: "s3://scripts/install.sh".into(),
            args: vec!["-v".into(), "1".into()],
        }]
    );
    let seen = seen.lock().unwrap().clone();
    let operations: Vec<&str> = seen.iter().filter_map(|c| c.split(' ').next()).collect();
    assert!(
        operations
            .iter()
            .all(|o| o.starts_with("Describe") || o.starts_with("List") || o.starts_with("Get")),
        "read-only: {operations:?}"
    );
    assert!(!operations.contains(&"ListInstanceFleets"));
}

#[tokio::test]
async fn a_fleet_cluster_lists_its_fleets() {
    let (emr, seen) = client(|operation, body| match operation {
        "DescribeCluster" => (
            200,
            format!(
                r#"{{"Cluster":{}}}"#,
                web().replace("INSTANCE_GROUP", "INSTANCE_FLEET")
            ),
        ),
        _ => answer(operation, body),
    });
    let d = emr.cluster_details(ID).await.unwrap();
    assert!(EmrClient::fleets(&d));
    assert_eq!(
        emr.instances(ID, true).await.unwrap(),
        [InstanceGroup {
            name: "Core".into(),
            node_type: "Core".into(),
            market: "On-Demand and Spot".into(),
            instance_type: "m5.xlarge, c5.xlarge".into(),
            requested: Some(6),
            running: Some(3),
            state: "RUNNING".into(),
        }]
    );
    let seen = seen.lock().unwrap().clone();
    assert!(!seen.iter().any(|c| c.starts_with("ListInstanceGroups")));
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_failed_cluster_fails_it() {
    let (emr, _) = client(|operation, body| match operation {
        "ListInstanceGroups"
        | "ListSteps"
        | "ListBootstrapActions"
        | "GetAutoTerminationPolicy" => denied(operation),
        _ => answer(operation, body),
    });
    let d = emr.cluster_details(ID).await.unwrap();
    assert_eq!(d.cluster.name, "web");
    assert!(emr
        .instances(ID, false)
        .await
        .unwrap_err()
        .starts_with("EMR ListInstanceGroups"));
    assert!(emr
        .steps(ID)
        .await
        .unwrap_err()
        .starts_with("EMR ListSteps"));
    assert!(emr
        .bootstrap_actions(ID)
        .await
        .unwrap_err()
        .starts_with("EMR ListBootstrapActions"));
    assert!(d
        .idle_timeout
        .unwrap_err()
        .starts_with("EMR GetAutoTerminationPolicy"));

    let (emr, _) = client(|operation, _| denied(operation));
    let error = emr.list_clusters().await.unwrap_err().to_string();
    assert!(error.starts_with("EMR ListClusters"), "{error}");
    let error = emr.cluster_details(ID).await.unwrap_err().to_string();
    assert!(error.starts_with("EMR DescribeCluster"), "{error}");

    let (emr, _) = client(|_, _| (200, "{}".into()));
    let error = emr.cluster_details(ID).await.unwrap_err().to_string();
    assert!(error.contains("not found or not accessible"), "{error}");
}

#[tokio::test]
async fn references_are_the_network_roles_and_log_bucket_by_arn() {
    let (emr, seen) = client(answer);
    let (d, arns) = emr.references(ID).await.unwrap();
    assert_eq!(d.subnet, "subnet-a");
    assert_eq!(
        arns,
        [
            "arn:aws:iam::999999999999:role/EMR_DefaultRole",
            "arn:aws:iam::999999999999:instance-profile/EMR_EC2_DefaultRole",
            "arn:aws:s3:::emr-logs",
        ]
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "no tab read: {seen:?}");
}
