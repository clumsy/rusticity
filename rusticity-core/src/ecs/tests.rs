use crate::config::AwsConfig;
use crate::ecs::EcsClusterDetail;
use crate::EcsClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const DENIED: &str = r#"{"__type":"AccessDeniedException","message":"User is not authorized to perform: ecs:DescribeClusters"}"#;

/// Two pages of ARNs.
const PAGE_1: &str =
    r#"{"clusterArns":["arn:aws:ecs:us-east-1:123456789012:cluster/web"],"nextToken":"t2"}"#;
const PAGE_2: &str = r#"{"clusterArns":["arn:aws:ecs:us-east-1:123456789012:cluster/batch",
 "arn:aws:ecs:us-east-1:123456789012:cluster/gone"]}"#;

/// All three in one call: `gone` was deleted between the two reads.
const DESCRIBED: &str = r#"{"clusters":[{"clusterName":"web",
 "clusterArn":"arn:aws:ecs:us-east-1:123456789012:cluster/web","status":"ACTIVE",
 "activeServicesCount":3,"runningTasksCount":8,"pendingTasksCount":1,
 "registeredContainerInstancesCount":2,
 "settings":[{"name":"containerInsights","value":"enhanced"}],
 "serviceConnectDefaults":{"namespace":"internal"},
 "defaultCapacityProviderStrategy":[{"capacityProvider":"FARGATE","weight":1,"base":0},
  {"capacityProvider":"FARGATE_SPOT","weight":4}]},
 {"clusterName":"batch",
 "clusterArn":"arn:aws:ecs:us-east-1:123456789012:cluster/batch","status":"PROVISIONING",
 "activeServicesCount":0,"runningTasksCount":0,"pendingTasksCount":0,
 "registeredContainerInstancesCount":0}],
 "failures":[{"arn":"arn:aws:ecs:us-east-1:123456789012:cluster/gone","reason":"MISSING"}]}"#;

type Respond = fn(&str, &str) -> (u16, &'static str);

/// A client in us-east-1 that answers each ECS request with
/// `respond(operation, body)`; it records each method and operation.
fn client(respond: Respond) -> (EcsClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {operation} {body}", request.method()));
        let (status, answer) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let client = EcsClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ));
    (client, seen)
}

fn answer(operation: &str, body: &str) -> (u16, &'static str) {
    match operation {
        "ListClusters" if body.contains("t2") => (200, PAGE_2),
        "ListClusters" => (200, PAGE_1),
        "DescribeClusters" => (200, DESCRIBED),
        _ => (
            400,
            r#"{"__type":"InvalidParameterException","message":"unexpected"}"#,
        ),
    }
}

#[tokio::test]
async fn every_page_of_clusters_reads_with_its_settings() {
    let (ecs, seen) = client(answer);
    let clusters = ecs.list_clusters().await.unwrap();
    let names: Vec<_> = clusters.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["batch", "web"], "by name, without the deleted one");

    let web = &clusters[1];
    assert_eq!(
        *web,
        crate::ecs::EcsCluster {
            name: "web".into(),
            arn: "arn:aws:ecs:us-east-1:123456789012:cluster/web".into(),
            status: "ACTIVE".into(),
            active_services: 3,
            running_tasks: 8,
            pending_tasks: 1,
            container_instances: 2,
            container_insights: "enhanced".into(),
            capacity_providers: vec!["FARGATE".into(), "FARGATE_SPOT".into()],
            strategy: vec![("FARGATE".into(), 0, 1), ("FARGATE_SPOT".into(), 0, 4)],
            default_namespace: "internal".into(),
        }
    );
    // A setting or strategy the API did not return stays unread.
    let batch = &clusters[0];
    assert_eq!(batch.status, "PROVISIONING");
    assert_eq!(batch.container_insights, "");
    assert!(batch.capacity_providers.is_empty());

    // Only reads, each describe with the settings.
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().all(|r| r.starts_with("POST ")), "{seen:?}");
    let operations: Vec<_> = seen
        .iter()
        .map(|r| r.split(' ').nth(1).unwrap_or_default())
        .collect();
    assert_eq!(
        operations,
        ["ListClusters", "ListClusters", "DescribeClusters"],
        "{seen:?}"
    );
    assert_eq!(seen[2].matches("cluster/").count(), 3, "one call for all");
    assert!(
        seen.iter()
            .filter(|r| r.contains("DescribeClusters"))
            .all(|r| r.contains("SETTINGS")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn more_than_a_hundred_clusters_are_described_a_hundred_at_a_time() {
    fn many(operation: &str, _: &str) -> (u16, &'static str) {
        static PAGE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let page = PAGE.get_or_init(|| {
            let arns: Vec<String> = (0..150)
                .map(|i| format!("\"arn:aws:ecs:us-east-1:123456789012:cluster/c{i:03}\""))
                .collect();
            format!(r#"{{"clusterArns":[{}]}}"#, arns.join(","))
        });
        match operation {
            "ListClusters" => (200, page.as_str()),
            _ => (200, r#"{"clusters":[],"failures":[]}"#),
        }
    }
    let (ecs, seen) = client(many);
    ecs.list_clusters().await.unwrap();
    let seen = seen.lock().unwrap().clone();
    let batches: Vec<usize> = seen
        .iter()
        .filter(|r| r.contains("DescribeClusters"))
        .map(|r| r.matches("cluster/c").count())
        .collect();
    assert_eq!(batches, [100, 50], "{seen:?}");
}

#[tokio::test]
async fn a_denied_describe_fails_the_list() {
    let (ecs, _) = client(|operation, body| match operation {
        "DescribeClusters" => (400, DENIED),
        _ => answer(operation, body),
    });
    let error = ecs.list_clusters().await.unwrap_err().to_string();
    assert!(error.contains("not authorized"), "{error}");
}

// ── The page of a cluster ─────────────────────────────────────────────────────

const CLUSTER_ARN: &str = "arn:aws:ecs:us-east-1:123456789012:cluster/web";

/// `web` with its settings, statistics and tags: one draining service, two
/// capacity providers, one of them in the default strategy.
const PAGE_CLUSTER: &str = r#"{"clusters":[{"clusterName":"web",
 "clusterArn":"arn:aws:ecs:us-east-1:123456789012:cluster/web","status":"ACTIVE",
 "activeServicesCount":2,"runningTasksCount":3,"pendingTasksCount":1,
 "registeredContainerInstancesCount":1,
 "settings":[{"name":"containerInsights","value":"enabled"}],
 "statistics":[{"name":"runningEC2TasksCount","value":"1"},
  {"name":"drainingEC2ServiceCount","value":"1"},
  {"name":"drainingFargateServiceCount","value":"0"}],
 "tags":[{"key":"team","value":"web"}],
 "capacityProviders":["FARGATE","web-asg"],
 "defaultCapacityProviderStrategy":[{"capacityProvider":"web-asg","base":1,"weight":2}]}],
 "failures":[]}"#;

const SERVICES_1: &str =
    r#"{"serviceArns":["arn:aws:ecs:us-east-1:123456789012:service/web/api"],"nextToken":"s2"}"#;
const SERVICES_2: &str =
    r#"{"serviceArns":["arn:aws:ecs:us-east-1:123456789012:service/web/worker"]}"#;

/// `api` deploys again on Fargate; `worker` drains on a capacity provider.
const DESCRIBED_SERVICES: &str = r#"{"services":[{"serviceName":"api","platformVersion":"1.4.0",
 "serviceArn":"arn:aws:ecs:us-east-1:123456789012:service/web/api","status":"ACTIVE",
 "schedulingStrategy":"REPLICA","desiredCount":2,"runningCount":2,"pendingCount":0,
 "launchType":"FARGATE",
 "taskDefinition":"arn:aws:ecs:us-east-1:123456789012:task-definition/api:7",
 "deployments":[{"status":"ACTIVE","rolloutState":"COMPLETED"},
  {"status":"PRIMARY","rolloutState":"IN_PROGRESS"}]},
 {"serviceName":"worker",
 "serviceArn":"arn:aws:ecs:us-east-1:123456789012:service/web/worker","status":"DRAINING",
 "schedulingStrategy":"DAEMON","desiredCount":1,"runningCount":1,"pendingCount":1,
 "capacityProviderStrategy":[{"capacityProvider":"web-asg","weight":1}],
 "taskDefinition":"arn:aws:ecs:us-east-1:123456789012:task-definition/worker:3",
 "deployments":[]}],"failures":[]}"#;

const TASKS: &str = r#"{"taskArns":["arn:aws:ecs:us-east-1:123456789012:task/web/abc",
 "arn:aws:ecs:us-east-1:123456789012:task/web/def",
 "arn:aws:ecs:us-east-1:123456789012:task/web/gone"]}"#;

/// `gone` stopped between the list and the describe.
const DESCRIBED_TASKS: &str = r#"{"tasks":[{"taskArn":"arn:aws:ecs:us-east-1:123456789012:task/web/abc",
 "lastStatus":"RUNNING","desiredStatus":"RUNNING",
 "taskDefinitionArn":"arn:aws:ecs:us-east-1:123456789012:task-definition/api:7",
 "healthStatus":"HEALTHY","createdAt":1767225600,"startedBy":"ecs-svc/123",
 "group":"service:api","launchType":"FARGATE","capacityProviderName":"FARGATE"},
 {"taskArn":"arn:aws:ecs:us-east-1:123456789012:task/web/def",
 "lastStatus":"PENDING","desiredStatus":"RUNNING",
 "taskDefinitionArn":"arn:aws:ecs:us-east-1:123456789012:task-definition/worker:3",
 "healthStatus":"UNKNOWN","group":"service:worker","launchType":"EC2",
 "containerInstanceArn":"arn:aws:ecs:us-east-1:123456789012:container-instance/web/ci1"}],
 "failures":[{"arn":"arn:aws:ecs:us-east-1:123456789012:task/web/gone","reason":"MISSING"}]}"#;

const STOPPED_TASKS: &str = r#"{"taskArns":["arn:aws:ecs:us-east-1:123456789012:task/web/old"]}"#;

const DESCRIBED_STOPPED: &str = r#"{"tasks":[{"taskArn":"arn:aws:ecs:us-east-1:123456789012:task/web/old",
 "lastStatus":"STOPPED","desiredStatus":"STOPPED","stoppedAt":1767229200,
 "stoppedReason":"Essential container in task exited",
 "taskDefinitionArn":"arn:aws:ecs:us-east-1:123456789012:task-definition/api:6"}],"failures":[]}"#;

const PROVIDERS: &str = r#"{"capacityProviders":[{"name":"FARGATE","status":"ACTIVE","type":"FARGATE"},
 {"name":"web-asg","status":"ACTIVE","type":"EC2_AUTOSCALING",
 "autoScalingGroupProvider":{
  "autoScalingGroupArn":"arn:aws:autoscaling:us-east-1:123456789012:autoScalingGroup:1111:autoScalingGroupName/web-asg",
  "managedScaling":{"status":"ENABLED","targetCapacity":100},
  "managedTerminationProtection":"DISABLED","managedDraining":"ENABLED"}}],"failures":[]}"#;

const INSTANCES: &str = r#"{"containerInstanceArns":["arn:aws:ecs:us-east-1:123456789012:container-instance/web/ci1"]}"#;

const DESCRIBED_INSTANCES: &str = r#"{"containerInstances":[{
 "containerInstanceArn":"arn:aws:ecs:us-east-1:123456789012:container-instance/web/ci1",
 "ec2InstanceId":"i-0abc","status":"ACTIVE","runningTasksCount":1,"pendingTasksCount":1,
 "remainingResources":[{"name":"CPU","type":"INTEGER","integerValue":1536},
  {"name":"MEMORY","type":"INTEGER","integerValue":3072},
  {"name":"PORTS","type":"STRINGSET","stringSetValue":["22"]}],
 "versionInfo":{"agentVersion":"1.89.1"},"capacityProviderName":"web-asg"}],"failures":[]}"#;

fn page(operation: &str, body: &str) -> (u16, &'static str) {
    match operation {
        "DescribeClusters" => (200, PAGE_CLUSTER),
        "ListServices" if body.contains("s2") => (200, SERVICES_2),
        "ListServices" => (200, SERVICES_1),
        "DescribeServices" => (200, DESCRIBED_SERVICES),
        "ListTasks" if body.contains("STOPPED") => (200, STOPPED_TASKS),
        "ListTasks" => (200, TASKS),
        "DescribeTasks" if body.contains("web/old") => (200, DESCRIBED_STOPPED),
        "DescribeTasks" => (200, DESCRIBED_TASKS),
        "DescribeCapacityProviders" => (200, PROVIDERS),
        "ListContainerInstances" => (200, INSTANCES),
        "DescribeContainerInstances" => (200, DESCRIBED_INSTANCES),
        _ => (
            400,
            r#"{"__type":"InvalidParameterException","message":"unexpected"}"#,
        ),
    }
}

fn operations(seen: &[String]) -> Vec<&str> {
    seen.iter()
        .map(|r| r.split(' ').nth(1).unwrap_or_default())
        .collect()
}

/// The page of `cluster`, then the own read of each of its tabs.
async fn with_tabs(ecs: &EcsClient, cluster: &str) -> EcsClusterDetail {
    let mut detail = ecs.cluster_details(cluster).await.unwrap();
    detail.services = Some(ecs.services(cluster).await);
    detail.tasks = Some(ecs.tasks(cluster, false).await);
    detail.stopped_tasks = Some(ecs.tasks(cluster, true).await);
    let (providers, instances) = ecs
        .infrastructure(cluster, detail.providers.clone(), &detail.cluster.strategy)
        .await;
    detail.capacity_providers = Some(providers);
    detail.container_instances = Some(instances);
    detail
}

#[tokio::test]
async fn a_cluster_page_reads_the_cluster_again_and_each_tab_on_its_own() {
    use crate::ecs::{CapacityProvider, ContainerInstance, EcsService, EcsTask};
    let (ecs, seen) = client(page);
    let detail = ecs.cluster_details(CLUSTER_ARN).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the cluster alone");
    assert_eq!(
        (&detail.services, &detail.tasks, &detail.capacity_providers),
        (&None, &None, &None)
    );
    seen.lock().unwrap().clear();
    let detail = with_tabs(&ecs, CLUSTER_ARN).await;

    assert_eq!(detail.cluster.name, "web");
    assert_eq!(detail.cluster.container_insights, "enabled");
    assert_eq!(detail.cluster.capacity_providers, ["web-asg"]);
    assert_eq!(detail.draining_services, Some(1), "EC2 and Fargate summed");
    assert_eq!(detail.tags, [("team".to_string(), "web".to_string())]);

    let services = detail.services.unwrap().unwrap();
    assert_eq!(
        services,
        [
            EcsService {
                name: "api".into(),
                arn: "arn:aws:ecs:us-east-1:123456789012:service/web/api".into(),
                status: "ACTIVE".into(),
                scheduling_strategy: "REPLICA".into(),
                desired: 2,
                running: 2,
                pending: 0,
                launch_type: "FARGATE".into(),
                capacity_providers: vec![],
                task_definition: "arn:aws:ecs:us-east-1:123456789012:task-definition/api:7".into(),
                last_deployment: "IN_PROGRESS".into(),
                platform_version: "1.4.0".into(),
            },
            EcsService {
                name: "worker".into(),
                arn: "arn:aws:ecs:us-east-1:123456789012:service/web/worker".into(),
                status: "DRAINING".into(),
                scheduling_strategy: "DAEMON".into(),
                desired: 1,
                running: 1,
                pending: 1,
                launch_type: String::new(),
                capacity_providers: vec!["web-asg".into()],
                task_definition: "arn:aws:ecs:us-east-1:123456789012:task-definition/worker:3"
                    .into(),
                last_deployment: String::new(),
                platform_version: String::new(),
            },
        ],
        "the primary deployment, not the one before it"
    );

    let tasks = detail.tasks.unwrap().unwrap();
    assert_eq!(
        tasks.len(),
        2,
        "a task gone before the describe is left out"
    );
    assert_eq!(
        tasks[0],
        EcsTask {
            arn: "arn:aws:ecs:us-east-1:123456789012:task/web/abc".into(),
            last_status: "RUNNING".into(),
            desired_status: "RUNNING".into(),
            task_definition: "arn:aws:ecs:us-east-1:123456789012:task-definition/api:7".into(),
            health_status: "HEALTHY".into(),
            created: "2026-01-01T00:00:00Z".into(),
            started_by: "ecs-svc/123".into(),
            group: "service:api".into(),
            launch_type: "FARGATE".into(),
            capacity_provider: "FARGATE".into(),
            container_instance: String::new(),
            ..Default::default()
        }
    );
    let stopped = detail.stopped_tasks.unwrap().unwrap();
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].last_status, "STOPPED");
    assert_eq!(
        stopped[0].stopped_reason,
        "Essential container in task exited"
    );
    assert_eq!(stopped[0].stopped_at, "2026-01-01T01:00:00Z");
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .any(|r| r.contains("ListTasks") && r.contains("\"desiredStatus\":\"STOPPED\"")),
        "the stopped ones by desired status"
    );
    assert_eq!(
        tasks[1].container_instance,
        "arn:aws:ecs:us-east-1:123456789012:container-instance/web/ci1"
    );
    assert_eq!(tasks[1].created, "", "not returned, not made up");

    assert_eq!(
        detail.capacity_providers.unwrap().unwrap(),
        [
            CapacityProvider {
                name: "FARGATE".into(),
                kind: "FARGATE".into(),
                ..Default::default()
            },
            CapacityProvider {
                name: "web-asg".into(),
                kind: "EC2_AUTOSCALING".into(),
                auto_scaling_group: "arn:aws:autoscaling:us-east-1:123456789012:autoScalingGroup:1111:autoScalingGroupName/web-asg".into(),
                managed_scaling: "ENABLED".into(),
                managed_termination_protection: "DISABLED".into(),
                managed_draining: "ENABLED".into(),
                base: Some(1),
                weight: Some(2),
            },
        ]
    );
    assert_eq!(
        detail.container_instances.unwrap().unwrap(),
        [ContainerInstance {
            arn: "arn:aws:ecs:us-east-1:123456789012:container-instance/web/ci1".into(),
            ec2_instance: "i-0abc".into(),
            status: "ACTIVE".into(),
            running_tasks: 1,
            cpu_available: Some(1536),
            memory_available: Some(3072),
            agent_version: "1.89.1".into(),
            capacity_provider: "web-asg".into(),
        }]
    );

    // Only reads: the cluster with its settings, statistics and tags first,
    // then the tabs, every list page and up to 100 a page.
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().all(|r| r.starts_with("POST ")), "{seen:?}");
    let ops = operations(&seen);
    assert_eq!(ops[0], "DescribeClusters", "{seen:?}");
    for field in ["SETTINGS", "STATISTICS", "TAGS"] {
        assert!(seen[0].contains(field), "{field}: {seen:?}");
    }
    let mut rest: Vec<&str> = ops[1..].to_vec();
    rest.sort();
    assert_eq!(
        rest,
        [
            "DescribeCapacityProviders",
            "DescribeContainerInstances",
            "DescribeServices",
            "DescribeTasks",
            "DescribeTasks",
            "ListContainerInstances",
            "ListServices",
            "ListServices",
            "ListTasks",
            "ListTasks",
        ],
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .filter(|r| r.contains(" List"))
            .all(|r| r.contains("\"maxResults\":100")),
        "{seen:?}"
    );
    let providers = seen
        .iter()
        .find(|r| r.contains("DescribeCapacityProviders"))
        .unwrap();
    assert!(
        providers.contains("FARGATE") && providers.contains("web-asg"),
        "the providers of the cluster only: {providers}"
    );
}

#[tokio::test]
async fn services_are_described_ten_at_a_time_and_tasks_a_hundred() {
    fn many(operation: &str, body: &str) -> (u16, &'static str) {
        static SERVICES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        static TASKS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let list = |kind: &str, key: &str, count: usize| {
            let arns: Vec<String> = (0..count)
                .map(|i| format!("\"arn:aws:ecs:us-east-1:123456789012:{kind}/web/x{i:03}\""))
                .collect();
            format!(r#"{{"{key}":[{}]}}"#, arns.join(","))
        };
        match operation {
            "ListServices" => (
                200,
                SERVICES.get_or_init(|| list("service", "serviceArns", 25)),
            ),
            "ListTasks" if body.contains("STOPPED") => (200, r#"{"taskArns":[]}"#),
            "ListTasks" => (200, TASKS.get_or_init(|| list("task", "taskArns", 150))),
            "DescribeServices" => (200, r#"{"services":[],"failures":[]}"#),
            "DescribeTasks" => (200, r#"{"tasks":[],"failures":[]}"#),
            "ListContainerInstances" => (200, r#"{"containerInstanceArns":[]}"#),
            _ => page(operation, body),
        }
    }
    let (ecs, seen) = client(many);
    let detail = with_tabs(&ecs, "web").await;
    assert!(detail.services.unwrap().is_ok() && detail.tasks.unwrap().is_ok());
    let seen = seen.lock().unwrap().clone();
    let batches = |operation: &str, kind: &str| -> Vec<usize> {
        seen.iter()
            .filter(|r| r.contains(operation))
            .map(|r| r.matches(&format!("{kind}/web/x")).count())
            .collect()
    };
    assert_eq!(batches("DescribeServices", "service"), [10, 10, 5]);
    assert_eq!(batches("DescribeTasks", "task"), [100, 50]);
    assert!(
        !seen
            .iter()
            .any(|r| r.contains("DescribeContainerInstances")),
        "no container instance, no describe: {seen:?}"
    );
}

#[tokio::test]
async fn a_failed_tab_fails_alone() {
    let (ecs, _) = client(|operation, body| match operation {
        "ListTasks" => (
            400,
            r#"{"__type":"AccessDeniedException","message":"User is not authorized to perform: ecs:ListTasks"}"#,
        ),
        _ => page(operation, body),
    });
    let detail = with_tabs(&ecs, "web").await;
    let error = detail.tasks.unwrap().unwrap_err();
    assert!(
        error.contains("ECS ListTasks") && error.contains("not authorized"),
        "{error}"
    );
    assert!(detail.stopped_tasks.unwrap().is_err());
    assert_eq!(
        detail.services.unwrap().unwrap().len(),
        2,
        "the other tabs are read"
    );
    assert_eq!(detail.capacity_providers.unwrap().unwrap().len(), 2);
    assert_eq!(detail.container_instances.unwrap().unwrap().len(), 1);
}

#[tokio::test]
async fn a_cluster_gone_fails_the_page_and_one_with_no_providers_reads_none() {
    let (ecs, seen) = client(|operation, body| match operation {
        "DescribeClusters" => (
            200,
            r#"{"clusters":[],"failures":[{"arn":"arn:aws:ecs:us-east-1:123456789012:cluster/web","reason":"MISSING"}]}"#,
        ),
        _ => page(operation, body),
    });
    let error = ecs.cluster_details("web").await.unwrap_err().to_string();
    assert_eq!(error, "ECS cluster web: MISSING");
    assert_eq!(seen.lock().unwrap().len(), 1, "no tab is read");

    let (ecs, seen) = client(|operation, body| match operation {
        "DescribeClusters" => (
            200,
            r#"{"clusters":[{"clusterName":"web","clusterArn":"arn:aws:ecs:us-east-1:123456789012:cluster/web","status":"ACTIVE"}],"failures":[]}"#,
        ),
        _ => page(operation, body),
    });
    let detail = with_tabs(&ecs, "web").await;
    assert_eq!(detail.capacity_providers.unwrap().unwrap(), []);
    assert_eq!(detail.draining_services, None, "no statistics, no count");
    let seen = seen.lock().unwrap().clone();
    assert!(
        !seen.iter().any(|r| r.contains("DescribeCapacityProviders")),
        "{seen:?}"
    );
}
