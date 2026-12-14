//! AWS Config timelines: the type and identifiers each kind is found by, the
//! Region that records it, what changed between two items, and the reads
//! against a fake AWS Config (JSON 1.1; the operation is the `X-Amz-Target`
//! header). No test makes an AWS request.
use super::*;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ACCOUNT: &str = "123456789012";

fn resource(kind: ResourceKind, id: &str, name: &str, arn: &str, region: &str) -> Resource {
    Resource {
        kind,
        id: id.into(),
        name: name.into(),
        arn: arn.into(),
        region: region.into(),
    }
}

#[test]
fn every_kind_config_records_has_its_types_and_the_rest_have_none() {
    use ResourceKind::*;
    let kinds = ResourceKind::ALL.into_iter().chain([
        Subnet,
        SecurityGroup,
        RouteTable,
        InternetGateway,
        VpcEndpoint,
        ElasticIp,
        NatGateway,
        NetworkAcl,
        EksCluster,
        EcsCluster,
        HostedZone,
        Parameter,
        Certificate,
        LoadBalancer,
        Distribution,
        TargetGroup,
        AutoScalingGroup,
        Cache,
        UserPool,
        DataStream,
        Pipeline,
        Volume,
        BuildProject,
        DeliveryStream,
        WebAcl,
        OpenSearchDomain,
        Workgroup,
        GlueJob,
        RedshiftCluster,
        Reference,
    ]);
    for kind in kinds {
        let types = config_types(kind);
        if matches!(kind, LogGroup | Fsx | Parameter | Reference) {
            assert!(types.is_empty(), "{kind:?} is not recorded: {types:?}");
        } else {
            assert!(!types.is_empty(), "{kind:?}");
            for t in types {
                assert_eq!(t.split("::").count(), 3, "{kind:?}: {t}");
                assert!(t.starts_with("AWS::"), "{kind:?}: {t}");
            }
        }
    }
    assert_eq!(
        config_types(Api),
        ["AWS::ApiGateway::RestApi", "AWS::ApiGatewayV2::Api"]
    );
    assert_eq!(config_types(ElasticIp), ["AWS::EC2::EIP"]);
}

#[test]
fn a_target_takes_the_identifiers_and_a_unique_name_only_where_config_needs_it() {
    let sg = resource(
        ResourceKind::SecurityGroup,
        "sg-1",
        "web",
        "arn:aws:ec2:us-east-2:123456789012:security-group/sg-1",
        "us-east-2",
    );
    // A Name tag is never looked up.
    assert_eq!(
        config_target(&sg, ACCOUNT),
        Some(ConfigTarget {
            types: vec!["AWS::EC2::SecurityGroup"],
            ids: vec!["sg-1".into()],
            name: None,
        })
    );
    // Config records a role by its unique ID: its name finds it.
    let role = resource(
        ResourceKind::Role,
        "Admin",
        "Admin",
        "arn:aws:iam::123456789012:role/Admin",
        "global",
    );
    let target = config_target(&role, ACCOUNT).unwrap();
    assert_eq!(target.name.as_deref(), Some("Admin"));
    assert!(target
        .ids
        .contains(&"arn:aws:iam::123456789012:role/Admin".to_string()));
    // A queue by its URL and its ARN.
    let queue = resource(ResourceKind::Queue, "orders", "orders", "", "us-east-2");
    assert_eq!(
        config_target(&queue, ACCOUNT).unwrap().ids,
        [
            "https://sqs.us-east-2.amazonaws.com/123456789012/orders",
            "arn:aws:sqs:us-east-2:123456789012:orders"
        ]
    );
    let db = resource(ResourceKind::Database, "main", "main", "", "us-east-2");
    assert_eq!(
        config_target(&db, ACCOUNT).unwrap().name.as_deref(),
        Some("main")
    );
    // Not recorded by AWS Config, or nothing to look up.
    let group = resource(ResourceKind::LogGroup, "/aws/lambda/x", "", "", "us-east-2");
    assert_eq!(config_target(&group, ACCOUNT), None);
    let topic = resource(ResourceKind::Topic, "orders", "orders", "", "us-east-2");
    assert_eq!(config_target(&topic, ACCOUNT), None);
}

#[test]
fn each_resource_is_read_in_the_region_that_records_it() {
    let at = |kind, region| {
        config_region(&resource(kind, "x", "x", "", region), "eu-west-1").map(str::to_string)
    };
    assert_eq!(
        at(ResourceKind::Instance, "us-east-2").as_deref(),
        Some("us-east-2")
    );
    assert_eq!(
        at(ResourceKind::Bucket, "ap-south-1").as_deref(),
        Some("ap-south-1")
    );
    assert_eq!(at(ResourceKind::Bucket, ""), None, "Region not read");
    // Home Region only.
    assert_eq!(
        at(ResourceKind::HostedZone, "global").as_deref(),
        Some("us-east-1")
    );
    assert_eq!(
        at(ResourceKind::PublicRepository, "").as_deref(),
        Some("us-east-1")
    );
    assert_eq!(
        at(ResourceKind::Distribution, "").as_deref(),
        Some("us-east-1")
    );
    // IAM: the Region in use.
    assert_eq!(
        at(ResourceKind::Role, "global").as_deref(),
        Some("eu-west-1")
    );
}

fn item(status: &str, configuration: &str) -> ConfigItem {
    ConfigItem {
        status: status.into(),
        configuration: configuration.into(),
        ..Default::default()
    }
}

fn relationship(name: &str, id: &str) -> Relationship {
    Relationship {
        name: name.into(),
        resource_type: "AWS::EC2::NetworkInterface".into(),
        resource_id: id.into(),
        resource_name: String::new(),
    }
}

#[test]
fn changes_name_each_field_that_moved_since_the_item_before() {
    let mut before = item(
        "OK",
        r#"{"description":"web","ipPermissions":[{"fromPort":80,"ipRanges":["0.0.0.0/0"]}],"old":true,"ports":[1,2]}"#,
    );
    before.tags.insert("team".into(), "web".into());
    before.tags.insert("gone".into(), "x".into());
    before
        .supplementary
        .insert("Policy".into(), r#"{"text":"a"}"#.into());
    before.relationships = vec![relationship("Is attached to", "eni-1")];
    let mut after = item(
        "OK",
        r#"{"description":"api","ipPermissions":[{"fromPort":443,"ipRanges":["0.0.0.0/0"]}],"new":{"a":1},"ports":[1,2,3]}"#,
    );
    after.tags.insert("team".into(), "api".into());
    after
        .supplementary
        .insert("Policy".into(), r#"{"text":"b"}"#.into());
    after.relationships = vec![relationship("Is attached to", "eni-2")];
    let moved = changes(&before, &after).unwrap();
    let changed = |path: &str, previous: &str, updated: &str| Change::Changed {
        path: path.into(),
        previous: previous.into(),
        updated: updated.into(),
    };
    assert_eq!(
        moved.configuration,
        [
            changed("configuration.description", "web", "api"),
            // Arrays of one length by element; others whole.
            changed("configuration.ipPermissions[0].fromPort", "80", "443"),
            Change::Added {
                path: "configuration.new".into(),
                value: r#"{"a":1}"#.into(),
            },
            Change::Removed {
                path: "configuration.old".into(),
                value: "true".into(),
            },
            changed("configuration.ports", "[1,2]", "[1,2,3]"),
            changed("supplementaryConfiguration.Policy.text", "a", "b"),
            Change::Removed {
                path: "tags.gone".into(),
                value: "x".into(),
            },
            changed("tags.team", "web", "api"),
        ]
    );
    assert_eq!(
        moved.relationships,
        [
            RelationshipChange::Added(relationship("Is attached to", "eni-2")),
            RelationshipChange::Removed(relationship("Is attached to", "eni-1")),
        ]
    );
    // Nothing moved: no changes, but a comparison.
    assert_eq!(changes(&after, &after), Some(Changes::default()));
    // Text that is not JSON compares as one value.
    assert_eq!(
        changes(&item("OK", "a b"), &item("OK", "a c"))
            .unwrap()
            .configuration,
        [changed("configuration", "a b", "a c")]
    );
}

#[test]
fn an_item_with_no_configuration_recorded_compares_with_nothing() {
    let recorded = item("OK", r#"{"a":1}"#);
    for status in [
        "ResourceNotRecorded",
        "ResourceDeleted",
        "ResourceDeletedNotRecorded",
    ] {
        assert_eq!(changes(&item(status, ""), &recorded), None, "{status}");
        assert_eq!(changes(&recorded, &item(status, "")), None, "{status}");
    }
    assert!(changes(&item(DISCOVERED, r#"{"a":0}"#), &recorded).is_some());
}

/// A fake AWS Config in us-east-2: each call answered by `respond(operation,
/// request body)`, each request recorded.
#[derive(Clone)]
struct Fake {
    seen: Arc<Mutex<Vec<(String, Value)>>>,
}

type Respond = fn(&str, &Value) -> String;

impl Fake {
    fn client(respond: Respond) -> (ConfigServiceClient, Self) {
        let fake = Self {
            seen: Arc::new(Mutex::new(Vec::new())),
        };
        let seen = fake.seen.clone();
        let http = infallible_client_fn(move |request| {
            let op = request
                .headers()
                .get("x-amz-target")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_string();
            let body: Value = request
                .body()
                .bytes()
                .and_then(|b| serde_json::from_slice(b).ok())
                .unwrap_or(Value::Null);
            let answer = respond(&op, &body);
            seen.lock().unwrap().push((op, body));
            http::Response::builder()
                .status(200)
                .body(answer.into_bytes())
                .unwrap()
        });
        let sdk_config = aws_config::SdkConfig::builder()
            .behavior_version(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new("us-east-2"))
            .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
                aws_sdk_iam::config::Credentials::new("test", "test", None, None, "test"),
            ))
            .retry_config(aws_config::retry::RetryConfig::disabled())
            .http_client(http)
            .build();
        let client =
            ConfigServiceClient::new(AwsConfig::from_sdk_config(sdk_config, "us-east-2", ACCOUNT));
        (client, fake)
    }

    fn seen(&self) -> Vec<(String, Value)> {
        self.seen.lock().unwrap().clone()
    }

    /// The `nextToken` of each GetResourceConfigHistory call.
    fn tokens(&self) -> Vec<Option<String>> {
        self.seen()
            .into_iter()
            .filter(|(op, _)| op == "GetResourceConfigHistory")
            .map(|(_, body)| body["nextToken"].as_str().map(str::to_string))
            .collect()
    }
}

fn identifiers(found: &[(&str, &str, &str)]) -> String {
    let found: Vec<Value> = found
        .iter()
        .map(|(t, id, name)| {
            serde_json::json!({"resourceType": t, "resourceId": id, "resourceName": name})
        })
        .collect();
    serde_json::json!({ "resourceIdentifiers": found }).to_string()
}

#[tokio::test]
async fn a_resource_is_found_by_its_identifiers_else_by_its_unique_name() {
    let (config, fake) = Fake::client(|op, body| {
        assert_eq!(op, "ListDiscoveredResources");
        let ids = body["resourceIds"].as_array().cloned().unwrap_or_default();
        if ids.iter().any(|id| id == "sg-1") {
            return identifiers(&[("AWS::EC2::SecurityGroup", "sg-1", "web")]);
        }
        if body["resourceName"] == "Admin" {
            // A name lookup may list others that start with it.
            return identifiers(&[
                ("AWS::IAM::Role", "AROA1", "Admin"),
                ("AWS::IAM::Role", "AROA2", "Admin2"),
            ]);
        }
        identifiers(&[])
    });
    let sg = ConfigTarget {
        types: vec!["AWS::EC2::SecurityGroup"],
        ids: vec!["sg-1".into()],
        name: None,
    };
    assert_eq!(
        config.find(&sg).await.unwrap(),
        Some(ConfigResource {
            resource_type: "AWS::EC2::SecurityGroup".into(),
            resource_id: "sg-1".into(),
        })
    );
    let role = ConfigTarget {
        types: vec!["AWS::IAM::Role"],
        ids: vec![
            "Admin".into(),
            "arn:aws:iam::123456789012:role/Admin".into(),
        ],
        name: Some("Admin".into()),
    };
    assert_eq!(
        config.find(&role).await.unwrap().unwrap().resource_id,
        "AROA1"
    );
    let bodies: Vec<Value> = fake.seen().into_iter().map(|(_, body)| body).collect();
    assert_eq!(bodies[0]["resourceType"], "AWS::EC2::SecurityGroup");
    assert_eq!(
        bodies[1]["resourceIds"][1],
        "arn:aws:iam::123456789012:role/Admin"
    );
    assert_eq!(bodies[2]["resourceName"], "Admin");
    assert_eq!(bodies.len(), 3);

    // Not recorded: each type is looked up, then nothing.
    let api = ConfigTarget {
        types: vec!["AWS::ApiGateway::RestApi", "AWS::ApiGatewayV2::Api"],
        ids: vec!["a1".into()],
        name: None,
    };
    assert_eq!(config.find(&api).await.unwrap(), None);
    let looked: Vec<Value> = fake.seen().into_iter().skip(3).map(|(_, b)| b).collect();
    assert_eq!(looked[0]["resourceType"], "AWS::ApiGateway::RestApi");
    assert_eq!(looked[1]["resourceType"], "AWS::ApiGatewayV2::Api");
}

/// A configuration item as GetResourceConfigHistory returns it.
fn ci(at: i64, status: &str, description: &str) -> Value {
    serde_json::json!({
        "configurationItemCaptureTime": at,
        "configurationItemStatus": status,
        "resourceType": "AWS::EC2::SecurityGroup",
        "resourceId": "sg-1",
        "arn": "arn:aws:ec2:us-east-2:123456789012:security-group/sg-1",
        "configuration": format!(r#"{{"description":"{description}"}}"#),
        "relationships": [{
            "resourceType": "AWS::EC2::VPC",
            "resourceId": "vpc-1",
            "relationshipName": "Is contained in Vpc"
        }],
        "tags": {"team": "web"},
    })
}

fn history(items: Vec<Value>, next: Option<&str>) -> String {
    let mut page = serde_json::json!({ "configurationItems": items });
    if let Some(next) = next {
        page["nextToken"] = next.into();
    }
    page.to_string()
}

fn sg() -> ConfigResource {
    ConfigResource {
        resource_type: "AWS::EC2::SecurityGroup".into(),
        resource_id: "sg-1".into(),
    }
}

const BUDGET: Duration = Duration::from_secs(30);

#[tokio::test]
async fn a_read_goes_back_to_the_item_that_discovered_the_resource_and_stops() {
    // Two pages, then weeks of empty pages Config would answer too.
    let (config, fake) = Fake::client(|op, body| {
        assert_eq!(op, "GetResourceConfigHistory");
        assert_eq!(body["resourceId"], "sg-1");
        assert_eq!(body["limit"], 100);
        match body["nextToken"].as_str() {
            None => history(vec![ci(30, "OK", "c"), ci(20, "OK", "b")], Some("p2")),
            Some("p2") => history(vec![ci(10, DISCOVERED, "a")], Some("p3")),
            Some(_) => history(vec![], Some("p4")),
        }
    });
    let mut timeline = Timeline::new(sg());
    let (events, more) = timeline.page(&config, 50, BUDGET).await.unwrap();
    let statuses: Vec<&str> = events.iter().map(|e| e.item.status.as_str()).collect();
    assert_eq!(statuses, ["OK", "OK", DISCOVERED]);
    assert_eq!(events[0].item.capture_time, DateTime::from_timestamp(30, 0));
    assert_eq!(events[0].item.tags["team"], "web");
    assert_eq!(events[0].item.relationships[0].resource_id, "vpc-1");
    let described = |e: &Event| e.changes.clone().unwrap().configuration;
    assert_eq!(
        described(&events[0]),
        [Change::Changed {
            path: "configuration.description".into(),
            previous: "b".into(),
            updated: "c".into(),
        }]
    );
    assert_eq!(described(&events[1]).len(), 1);
    assert_eq!(events[2].changes, None, "nothing before the discovery");
    // The page after it may hold a resource of the same ID from before.
    assert!(more);
    assert_eq!(fake.tokens(), [None, Some("p2".to_string())]);
}

#[tokio::test]
async fn a_resource_config_does_not_record_shows_its_creation_at_once() {
    // Config records only the creation and deletion of a type it does not
    // record: the creation is the first item, with nothing to compare.
    let (config, fake) = Fake::client(|_, body| match body["nextToken"].as_str() {
        None => history(vec![ci(10, "ResourceNotRecorded", "")], Some("p2")),
        Some(_) => history(vec![], Some("p3")),
    });
    let mut timeline = Timeline::new(sg());
    let (events, more) = timeline.page(&config, 50, BUDGET).await.unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].item.status, "ResourceNotRecorded");
    assert_eq!(events[0].changes, None);
    assert!(more);
    assert_eq!(fake.tokens(), [None], "the weeks before it are not read");
}

#[tokio::test]
async fn an_event_waits_for_the_item_before_it_and_the_end_keeps_none() {
    let (config, fake) = Fake::client(|_, body| match body["nextToken"].as_str() {
        None => history(vec![ci(30, "OK", "c")], Some("p2")),
        Some("p2") => history(vec![ci(20, "OK", "b")], Some("p3")),
        _ => history(vec![ci(10, "OK", "a")], None),
    });
    let mut timeline = Timeline::new(sg());
    // One event a read: the newest waits for the page with the item before it.
    let (first, more) = timeline.page(&config, 1, BUDGET).await.unwrap();
    assert_eq!(first.len(), 1);
    assert!(first[0].changes.is_some());
    assert!(more);
    assert_eq!(fake.tokens().len(), 2);
    let (rest, more) = timeline.page(&config, 50, BUDGET).await.unwrap();
    assert_eq!(rest.len(), 2);
    // The oldest item Config keeps has none to compare with.
    assert!(rest[0].changes.is_some());
    assert_eq!(rest[1].changes, None);
    assert!(!more, "the history ended");
    assert_eq!(fake.tokens().len(), 3);
}

#[tokio::test]
async fn a_read_spends_its_budget_and_keeps_the_page_after_it() {
    // Week after week of nothing.
    let (config, fake) = Fake::client(|_, _| history(vec![], Some("next")));
    let mut timeline = Timeline::new(sg());
    let (events, more) = timeline.page(&config, 50, Duration::ZERO).await.unwrap();
    assert!(events.is_empty());
    assert!(more);
    assert_eq!(fake.tokens(), [None], "one call at least, then the budget");
    let _ = timeline.page(&config, 50, Duration::ZERO).await.unwrap();
    assert_eq!(fake.tokens(), [None, Some("next".to_string())]);
}

#[tokio::test]
async fn a_failed_call_fails_the_read() {
    let (config, _) = Fake::client(|_, _| "not json".into());
    let mut timeline = Timeline::new(sg());
    assert!(timeline.page(&config, 50, BUDGET).await.is_err());
}
