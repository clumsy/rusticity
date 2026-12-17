use super::{Broker, Revision, User};
use crate::config::AwsConfig;
use crate::MqClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ID: &str = "b-1234a5b6-78cd-901e-2fgh-3i45j6k178l9";
const RABBIT: &str = "b-9999a5b6-78cd-901e-2fgh-3i45j6k178l9";

fn web() -> String {
    format!(
        r#"{{"brokerName":"web","brokerId":"{ID}","brokerArn":"arn:aws:mq:us-east-2:999999999999:broker:web:{ID}",
"brokerState":"RUNNING","created":"2023-11-14T22:13:20.000Z","deploymentMode":"ACTIVE_STANDBY_MULTI_AZ",
"engineType":"ACTIVEMQ","engineVersion":"5.17.6","hostInstanceType":"mq.m5.large","authenticationStrategy":"SIMPLE",
"autoMinorVersionUpgrade":true,"publiclyAccessible":false,"storageType":"EFS",
"encryptionOptions":{{"kmsKeyId":"k-1","useAwsOwnedKey":false}},
"maintenanceWindowStartTime":{{"dayOfWeek":"MONDAY","timeOfDay":"03:00","timeZone":"UTC"}},
"logs":{{"general":true,"generalLogGroup":"/aws/amazonmq/broker/{ID}/general","audit":false,"auditLogGroup":"/aws/amazonmq/broker/{ID}/audit"}},
"subnetIds":["subnet-a","subnet-b"],"securityGroups":["sg-1"],
"brokerInstances":[{{"consoleURL":"https://b-1.mq.us-east-2.amazonaws.com:8162","endpoints":["ssl://b-1.mq.us-east-2.amazonaws.com:61617"],"ipAddress":"10.0.0.5"}},
{{"consoleURL":"https://b-2.mq.us-east-2.amazonaws.com:8162","endpoints":["ssl://b-2.mq.us-east-2.amazonaws.com:61617"]}}],
"configurations":{{"current":{{"id":"c-1","revision":2}}}},
"tags":{{"team":"web","env":"prod"}}}}"#
    )
}

fn rabbit() -> String {
    format!(
        r#"{{"brokerName":"events","brokerId":"{RABBIT}","brokerArn":"arn:aws:mq:us-east-2:999999999999:broker:events:{RABBIT}",
"brokerState":"CREATION_IN_PROGRESS","engineType":"RABBITMQ","deploymentMode":"SINGLE_INSTANCE"}}"#
    )
}

fn denied() -> (u16, String) {
    (
        403,
        r#"{"errorAttribute":"x","message":"not allowed"}"#.into(),
    )
}

fn answer(method: &str, path: &str, query: &str) -> (u16, String) {
    match (method, path) {
        ("GET", "/v1/brokers") if query.contains("t2") => (
            200,
            format!(
                r#"{{"brokerSummaries":[{{"brokerName":"events","brokerId":"{RABBIT}","brokerArn":"a2","brokerState":"CREATION_IN_PROGRESS","engineType":"RABBITMQ","deploymentMode":"SINGLE_INSTANCE"}}]}}"#
            ),
        ),
        ("GET", "/v1/brokers") => (
            200,
            format!(
                r#"{{"brokerSummaries":[{{"brokerName":"web","brokerId":"{ID}","brokerArn":"a1","brokerState":"RUNNING",
"engineType":"ACTIVEMQ","deploymentMode":"ACTIVE_STANDBY_MULTI_AZ","hostInstanceType":"mq.m5.large","created":"2023-11-14T22:13:20.000Z"}}],"nextToken":"t2"}}"#
            ),
        ),
        ("GET", p) if p.ends_with("/users") => (
            200,
            r#"{"users":[{"username":"zed"},{"username":"admin","pendingChange":"UPDATE"}]}"#.into(),
        ),
        ("GET", p) if p.ends_with("/revisions") => (
            200,
            r#"{"revisions":[{"revision":1,"created":"2023-11-14T22:13:20.000Z","description":"first"},
{"revision":2,"created":"2023-11-15T22:13:20.000Z","description":"second"}]}"#
                .into(),
        ),
        ("GET", p) if p.starts_with("/v1/brokers/") => {
            (200, if p.contains("9999") { rabbit() } else { web() })
        }
        _ => denied(),
    }
}

type Respond = fn(&str, &str, &str) -> (u16, String);

fn client(respond: Respond) -> (MqClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().clone();
        let method = request.method().to_string();
        let path = uri.path().to_string();
        let query = uri.query().unwrap_or_default().to_string();
        log.lock().unwrap().push(format!("{method} {path}?{query}"));
        let (status, answer) = respond(&method, &path, &query);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .header("x-amzn-errortype", "ForbiddenException")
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
    (MqClient::new(config), seen)
}

#[tokio::test]
async fn brokers_are_every_page_by_name() {
    let (mq, seen) = client(answer);
    let brokers = mq.list_brokers().await.unwrap();
    assert_eq!(
        brokers,
        [
            Broker {
                name: "events".into(),
                id: RABBIT.into(),
                arn: "a2".into(),
                state: "CREATION_IN_PROGRESS".into(),
                engine_type: "RABBITMQ".into(),
                deployment_mode: "SINGLE_INSTANCE".into(),
                ..Default::default()
            },
            Broker {
                name: "web".into(),
                id: ID.into(),
                arn: "a1".into(),
                state: "RUNNING".into(),
                engine_type: "ACTIVEMQ".into(),
                deployment_mode: "ACTIVE_STANDBY_MULTI_AZ".into(),
                instance_type: "mq.m5.large".into(),
                created: "2023-11-14 22:13:20 (UTC)".into(),
            },
        ]
    );
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_page_reads_the_broker_and_each_tab_reads_on_its_own() {
    let (mq, seen) = client(answer);
    let d = mq.broker_details(ID).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the broker alone");
    assert_eq!((&d.users, &d.revisions), (&None, &None));
    assert_eq!(d.broker.name, "web");
    assert_eq!(d.engine_version, "5.17.6");
    assert_eq!(d.authentication_strategy, "SIMPLE");
    assert_eq!(d.publicly_accessible, Some(false));
    assert_eq!(d.kms_key, "k-1");
    assert_eq!(d.maintenance_window, "MONDAY 03:00 UTC");
    assert_eq!(d.auto_minor_version_upgrade, Some(true));
    assert_eq!(d.storage_type, "EFS");
    assert_eq!((d.general_logs, d.audit_logs), (Some(true), Some(false)));
    assert_eq!(d.subnets, ["subnet-a", "subnet-b"]);
    assert_eq!(d.security_groups, ["sg-1"]);
    assert_eq!(d.console_urls.len(), 2);
    assert_eq!(d.endpoints.len(), 2);
    assert_eq!(d.configuration_id, "c-1");
    assert_eq!(d.configuration_revision, Some(2));
    assert_eq!(
        d.tags,
        [
            ("env".to_string(), "prod".to_string()),
            ("team".to_string(), "web".to_string())
        ]
    );
    assert_eq!(
        mq.users(ID).await.unwrap(),
        [
            User {
                username: "admin".into(),
                pending_change: "UPDATE".into()
            },
            User {
                username: "zed".into(),
                pending_change: String::new()
            },
        ],
        "by username, no password"
    );
    let revisions = mq.revisions(&d.configuration_id).await.unwrap();
    assert_eq!(
        revisions[0],
        Revision {
            revision: Some(2),
            created: "2023-11-15 22:13:20 (UTC)".into(),
            description: "second".into()
        },
        "newest first"
    );
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter().all(|c| c.starts_with("GET ")),
        "read-only: {seen:?}"
    );
    assert!(seen
        .iter()
        .any(|c| c.contains("/v1/configurations/c-1/revisions")));
}

#[tokio::test]
async fn a_broker_without_a_configuration_is_not_asked_for_revisions() {
    let (mq, seen) = client(answer);
    let d = mq.broker_details(RABBIT).await.unwrap();
    assert_eq!(d.configuration_id, "");
    assert_eq!(mq.revisions(&d.configuration_id).await, Ok(vec![]));
    let seen = seen.lock().unwrap().clone();
    assert!(
        !seen.iter().any(|c| c.contains("configurations")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_failed_broker_fails_it() {
    let (mq, _) = client(|method, path, query| {
        if path.ends_with("/users") || path.ends_with("/revisions") {
            denied()
        } else {
            answer(method, path, query)
        }
    });
    let d = mq.broker_details(ID).await.unwrap();
    assert_eq!(d.broker.name, "web");
    assert!(mq
        .users(ID)
        .await
        .unwrap_err()
        .starts_with("Amazon MQ ListUsers"));
    assert!(mq
        .revisions(&d.configuration_id)
        .await
        .unwrap_err()
        .starts_with("Amazon MQ ListConfigurationRevisions"));

    let (mq, _) = client(|_, _, _| denied());
    let error = mq.list_brokers().await.unwrap_err().to_string();
    assert!(error.starts_with("Amazon MQ ListBrokers"), "{error}");
    let error = mq.broker_details(ID).await.unwrap_err().to_string();
    assert!(error.starts_with("Amazon MQ DescribeBroker"), "{error}");

    let (mq, _) = client(|_, _, _| (200, "{}".into()));
    let error = mq.broker_details(ID).await.unwrap_err().to_string();
    assert!(error.contains("not found or not accessible"), "{error}");
}

#[tokio::test]
async fn references_are_the_key_and_the_log_groups_turned_on() {
    let (mq, _) = client(answer);
    let (d, arns) = mq.references(ID).await.unwrap();
    assert_eq!(d.subnets, ["subnet-a", "subnet-b"]);
    assert_eq!(
        arns,
        [
            "arn:aws:kms:us-east-2:999999999999:key/k-1".to_string(),
            format!(
                "arn:aws:logs:us-east-2:999999999999:log-group:/aws/amazonmq/broker/{ID}/general"
            ),
        ],
        "the audit log is off"
    );
}
