use super::*;

#[test]
fn finder_query_threshold_excludes_service_qualifiers_and_supports_unicode() {
    for input in ["", "@dynamodb", "@s3 ab", " a b "] {
        assert!(!SearchQuery::parse(input).unwrap().ready(), "{input}");
    }
    let query = SearchQuery::parse("@DDB abc").unwrap();
    assert!(query.ready());
    assert_eq!(query.kinds, [ResourceKind::Table]);
    assert!(SearchQuery::parse("@rds 数据库").unwrap().ready());
    assert!(SearchQuery::parse("@unknown abc").is_err());
    assert!(SearchQuery::parse("@ abc").is_err());
    let union = SearchQuery::parse("rusticity @s3 @dynamodb").unwrap();
    assert_eq!(union.text, "rusticity");
    assert_eq!(union.kinds.len(), 2);
    assert!(union.kinds.contains(&ResourceKind::Bucket));
}

#[test]
fn finder_index_query_quotes_input_and_limits_resource_types_and_region() {
    let query = SearchQuery::parse("@dynamodb orders service:iam")
        .unwrap()
        .index_query("us-east-2");
    assert_eq!(
        query,
        "orders* \"service:iam\" resourcetype:dynamodb:table region:us-east-2,global"
    );
    assert!(SearchQuery::parse("@apig test")
        .unwrap()
        .index_query("us-east-2")
        .contains("apigateway:restapis,apigateway:apis"));
}

#[test]
fn finder_normalizes_only_supported_openable_resource_types() {
    for (kind, typ, arn, id) in [
        (
            ResourceKind::Table,
            "dynamodb:table",
            "arn:aws:dynamodb:us-east-2:123456789012:table/orders",
            "orders",
        ),
        (
            ResourceKind::Bucket,
            "s3:bucket",
            "arn:aws:s3:::bucket",
            "bucket",
        ),
        (
            ResourceKind::Role,
            "iam:role",
            "arn:aws:iam::123456789012:role/path/role",
            "role",
        ),
        (
            ResourceKind::LogGroup,
            "logs:log-group",
            "arn:aws:logs:us-east-2:123456789012:log-group:/aws/lambda/fn:*",
            "/aws/lambda/fn",
        ),
        (
            ResourceKind::Database,
            "rds:db",
            "arn:aws:rds:us-east-2:123456789012:db:orders",
            "orders",
        ),
        (
            ResourceKind::Api,
            "apigateway:restapis",
            "arn:aws:apigateway:us-east-2::/restapis/abc",
            "abc",
        ),
        (
            ResourceKind::Stack,
            "cloudformation:stack",
            "arn:aws:cloudformation:us-east-2:123456789012:stack/orders/uuid",
            "orders",
        ),
        (
            ResourceKind::Repository,
            "ecr:repository",
            "arn:aws:ecr:us-east-2:123456789012:repository/path/repo",
            "path/repo",
        ),
    ] {
        let resource = Resource::from_index(typ, arn, "us-east-2").unwrap();
        assert_eq!(resource.kind, kind);
        assert_eq!(resource.id, id);
        assert_eq!(resource.arn, arn);
    }
    assert!(Resource::from_index(
        "rds:cluster",
        "arn:aws:rds:us-east-2:123456789012:cluster:c",
        "us-east-2"
    )
    .is_none());
    assert!(Resource::from_index(
        "lambda:function",
        "arn:aws:lambda:us-east-2:123456789012:function:fn:version",
        "us-east-2"
    )
    .is_none());
    assert!(Resource::from_index("s3:bucket", "bad-arn", "global").is_none());
}

#[tokio::test]
async fn finder_cached_fallback_streams_matching_sources_without_aws_calls() {
    let cache = Arc::new(Mutex::new(SearchCache::default()));
    {
        let mut cache = cache.lock().await;
        cache.index_unavailable = Some(Instant::now());
        cache.inventory.insert(
            ResourceKind::Table,
            (
                Instant::now(),
                vec![
                    Resource::new(
                        ResourceKind::Table,
                        "rusticity-orders",
                        "Orders",
                        "us-east-2",
                    ),
                    Resource::new(ResourceKind::Table, "unrelated", "Other", "us-east-2"),
                ],
                false,
            ),
        );
        cache.inventory.insert(
            ResourceKind::Bucket,
            (
                Instant::now(),
                vec![Resource::new(
                    ResourceKind::Bucket,
                    "rusticity-bucket",
                    "Bucket",
                    "global",
                )],
                true,
            ),
        );
    }
    // Dummy config has no credentials; cached inventories must not access AWS.
    let (tx, mut rx) = mpsc::channel(8);
    search(
        AwsConfig::dummy(Some("us-east-2".into())),
        SearchQuery::parse("@s3 @ddb rusticity").unwrap(),
        cache,
        tx,
    )
    .await;
    let mut rows = Vec::new();
    let mut finished = false;
    while let Some(update) = rx.recv().await {
        match update {
            SearchUpdate::Results(batch) => rows.extend(batch),
            SearchUpdate::Finished { limited } => {
                finished = true;
                assert!(limited);
            }
            SearchUpdate::Warning(warning) => panic!("Unexpected AWS read: {warning}"),
            _ => {}
        }
    }
    assert!(finished);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.id.starts_with("rusticity")));
}

#[tokio::test]
async fn finder_short_queries_do_not_send_requests() {
    let (tx, mut rx) = mpsc::channel(1);
    search(
        AwsConfig::dummy(None),
        SearchQuery::parse("@s3 ab").unwrap(),
        Arc::new(Mutex::new(SearchCache::default())),
        tx,
    )
    .await;
    assert!(rx.recv().await.is_none());
}

#[test]
fn finder_vpc_qualifier_and_ec2_resource_type_are_supported() {
    let query = SearchQuery::parse("@vpc network").unwrap();
    assert_eq!(query.kinds, [ResourceKind::Vpc]);
    assert!(query
        .index_query("us-east-2")
        .contains("resourcetype:ec2:vpc"));
    let ec2 = SearchQuery::parse("@ec2 vpc").unwrap();
    assert!(ec2.kinds.contains(&ResourceKind::Vpc));
    assert!(ec2.kinds.contains(&ResourceKind::Instance));
    let resource = Resource::from_index(
        "ec2:vpc",
        "arn:aws:ec2:us-east-2:123456789012:vpc/vpc-test",
        "us-east-2",
    )
    .unwrap();
    assert_eq!(resource.kind, ResourceKind::Vpc);
    assert_eq!(resource.kind.service(), "vpc");
    assert_eq!(resource.id, "vpc-test");
}

#[test]
fn finder_sns_qualifier_and_topic_resource_type_are_supported() {
    let query = SearchQuery::parse("@sns alerts").unwrap();
    assert_eq!(query.kinds, [ResourceKind::Topic]);
    assert!(query
        .index_query("us-east-2")
        .contains("resourcetype:sns:topic"));
    let resource = Resource::from_index(
        "sns:topic",
        "arn:aws:sns:us-east-2:123456789012:my-topic",
        "us-east-2",
    )
    .unwrap();
    assert_eq!(resource.kind, ResourceKind::Topic);
    assert_eq!(resource.kind.service(), "sns");
    assert_eq!(resource.id, "my-topic");
    assert_eq!(resource.arn, "arn:aws:sns:us-east-2:123456789012:my-topic");
}

#[test]
fn finder_prefix_terms_use_resource_explorer_wildcards_without_quotes() {
    for (input, prefix) in [
        ("@lambda Fsx", "fsx*"),
        (
            "@lambda BETA-SagemakerHyperpodEks-FsxDraKmsGrant",
            "beta-sagemakerhyperpodeks-fsxdrakmsgrant*",
        ),
        ("@lambda my_function.v2", "my_function.v2*"),
        ("@lambda fsx grant", "fsx* grant*"),
    ] {
        assert_eq!(
            SearchQuery::parse(input).unwrap().index_query("us-east-1"),
            format!("{prefix} resourcetype:lambda:function region:us-east-1,global")
        );
    }
}

#[test]
fn finder_syntax_bearing_terms_stay_literal_without_standalone_wildcards() {
    for (input, literal) in [
        ("service:iam", "\"service:iam\""),
        ("resourcetype:iam:role", "\"resourcetype:iam:role\""),
        ("tag:env", "\"tag:env\""),
        ("-orders", "\"-orders\""),
        ("fsx*", "\"fsx*\""),
        ("name,other", "\"name,other\""),
        ("name\"quoted", "\"name\\\"quoted\""),
        ("name\\path", "\"name\\\\path\""),
        ("(orders)", "\"(orders)\""),
    ] {
        let query = SearchQuery::parse(&format!("@lambda {input}")).unwrap();
        assert_eq!(
            query.index_query("us-east-1"),
            format!("{literal} resourcetype:lambda:function region:us-east-1,global")
        );
    }
}

#[test]
fn finder_region_qualifier_selects_regions_and_never_reaches_the_index_as_text() {
    let query = SearchQuery::parse("@lambda orders region:us-west-2").unwrap();
    assert_eq!(
        query.regions,
        crate::finder::RegionScope::List(vec!["us-west-2".into()])
    );
    // The index query is always built for the Region it runs in.
    assert_eq!(
        query.index_query("us-west-2"),
        "orders* resourcetype:lambda:function region:us-west-2,global"
    );
    // A malformed qualifier is an error, not a filter smuggled into the index.
    assert!(SearchQuery::parse("@lambda orders region:us-west-2,global").is_err());
    assert!(SearchQuery::parse("@lambda orders region:\"x\"").is_err());
}

#[test]
fn finder_sns_topic_arns_are_openable_but_subscription_arns_remain_references() {
    let arn = "arn:aws:sns:us-east-1:123456789012:orders.fifo";
    let topic = Resource::from_arn(arn).unwrap();
    assert_eq!(topic.kind, ResourceKind::Topic);
    assert_eq!(topic.id, "orders.fifo");
    assert_eq!(topic.arn, arn);
    let subscription = Resource::from_arn(&format!("{arn}:subscription-id")).unwrap();
    assert_eq!(subscription.kind, ResourceKind::Reference);
}

#[test]
fn finder_parameter_arns_open_by_name_with_the_slash_the_path_drops() {
    for (arn, name) in [
        (
            "arn:aws:ssm:us-east-2:123456789012:parameter/app/db/url",
            "/app/db/url",
        ),
        ("arn:aws:ssm:us-east-2:123456789012:parameter/db", "db"),
    ] {
        let parameter = Resource::from_arn(arn).unwrap();
        assert_eq!(parameter.kind, ResourceKind::Parameter, "{arn}");
        assert_eq!(
            (parameter.id.as_str(), parameter.name.as_str()),
            (name, name)
        );
        assert_eq!(parameter.arn, arn);
        let indexed = Resource::from_index("ssm:parameter", arn, "us-east-2").unwrap();
        assert_eq!(indexed, parameter, "a Resource Explorer row opens the same");
    }
    // Opened, never searched as an inventory; other SSM ARNs stay references.
    assert!(!ResourceKind::ALL.contains(&ResourceKind::Parameter));
    let document = Resource::from_arn("arn:aws:ssm:us-east-2:123456789012:document/run").unwrap();
    assert_eq!(document.kind, ResourceKind::Reference);
}

#[test]
fn finder_certificate_arns_open_by_certificate_id() {
    let arn = "arn:aws:acm:us-east-2:123456789012:certificate/1234-abcd";
    let certificate = Resource::from_arn(arn).unwrap();
    assert_eq!(certificate.kind, ResourceKind::Certificate);
    assert_eq!(
        (certificate.id.as_str(), certificate.arn.as_str()),
        ("1234-abcd", arn)
    );
    let indexed = Resource::from_index("acm:certificate", arn, "us-east-2").unwrap();
    assert_eq!(
        indexed, certificate,
        "a Resource Explorer row opens the same"
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::Certificate));
}

#[test]
fn finder_load_balancer_arns_open_by_arn_with_their_name() {
    for kind in ["app", "net", "gwy"] {
        let arn = format!(
            "arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/{kind}/web/50dc6c495c0c9188"
        );
        let lb = Resource::from_arn(&arn).unwrap();
        assert_eq!(lb.kind, ResourceKind::LoadBalancer, "{arn}");
        assert_eq!(
            (lb.id.as_str(), lb.name.as_str(), lb.arn.as_str()),
            (arn.as_str(), "web", arn.as_str()),
            "the ARN is the ID: the ELB API and its page go by it"
        );
        assert_eq!(lb.region, "us-east-2");
        let indexed = Resource::from_index(
            &format!("elasticloadbalancing:loadbalancer/{kind}"),
            &arn,
            "us-east-2",
        )
        .unwrap();
        assert_eq!(indexed, lb, "a Resource Explorer row opens the same");
    }
    // A Classic Load Balancer and a listener have no view.
    for arn in [
        "arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/classic-web",
        "arn:aws:elasticloadbalancing:us-east-2:123456789012:listener/app/web/50dc6c495c0c9188/f2f7dc8efc522ab2",
    ] {
        assert_eq!(
            Resource::from_arn(arn).unwrap().kind,
            ResourceKind::Reference,
            "{arn}"
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::LoadBalancer));
}

#[test]
fn finder_target_group_arns_open_by_arn_with_their_name() {
    let arn =
        "arn:aws:elasticloadbalancing:us-east-2:123456789012:targetgroup/web-tg/73e2d6bc24d8a067";
    let tg = Resource::from_arn(arn).unwrap();
    assert_eq!(tg.kind, ResourceKind::TargetGroup);
    assert_eq!(
        (
            tg.id.as_str(),
            tg.name.as_str(),
            tg.arn.as_str(),
            tg.region.as_str()
        ),
        (arn, "web-tg", arn, "us-east-2"),
        "the ARN is the ID: the ELB API and its page go by it"
    );
    let indexed =
        Resource::from_index("elasticloadbalancing:targetgroup", arn, "us-east-2").unwrap();
    assert_eq!(indexed, tg, "a Resource Explorer row opens the same");
    assert!(!ResourceKind::ALL.contains(&ResourceKind::TargetGroup));
}

#[test]
fn finder_sagemaker_endpoint_arns_open_by_name() {
    let arn = "arn:aws:sagemaker:us-east-2:123456789012:endpoint/churn";
    let endpoint = Resource::from_arn(arn).unwrap();
    assert_eq!(endpoint.kind, ResourceKind::SageMakerEndpoint);
    let found = (
        endpoint.id.as_str(),
        endpoint.arn.as_str(),
        endpoint.region.as_str(),
    );
    assert_eq!(found, ("churn", arn, "us-east-2"));
    let indexed = Resource::from_index("sagemaker:endpoint", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        endpoint,
        "a Resource Explorer row opens the same"
    );
    let config = "arn:aws:sagemaker:us-east-2:123456789012:endpoint-config/churn-config";
    assert_eq!(
        Resource::from_arn(config).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::SageMakerEndpoint));
}

#[test]
fn finder_hyperpod_cluster_arns_open_by_arn() {
    let arn = "arn:aws:sagemaker:us-east-2:123456789012:cluster/abc123def456";
    let cluster = Resource::from_arn(arn).unwrap();
    assert_eq!(cluster.kind, ResourceKind::HyperPodCluster);
    let found = (
        cluster.id.as_str(),
        cluster.name.as_str(),
        cluster.region.as_str(),
    );
    assert_eq!(
        found,
        (arn, "abc123def456", "us-east-2"),
        "the ARN ends in the cluster ID, not the name"
    );
    let indexed = Resource::from_index("sagemaker:cluster", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        cluster,
        "a Resource Explorer row opens the same"
    );
    for other in [
        "arn:aws:eks:us-east-2:123456789012:cluster/ml",
        "arn:aws:ecs:us-east-2:123456789012:cluster/web",
    ] {
        assert_ne!(
            Resource::from_arn(other).unwrap().kind,
            ResourceKind::HyperPodCluster
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::HyperPodCluster));
}

#[test]
fn finder_msk_cluster_arns_open_by_arn_and_show_the_name() {
    let arn = "arn:aws:kafka:us-east-2:123456789012:cluster/web/abc-1";
    let cluster = Resource::from_arn(arn).unwrap();
    assert_eq!(cluster.kind, ResourceKind::MskCluster);
    assert_eq!(
        (
            cluster.id.as_str(),
            cluster.name.as_str(),
            cluster.region.as_str()
        ),
        (arn, "web", "us-east-2")
    );
    let indexed = Resource::from_index("kafka:cluster", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        cluster,
        "a Resource Explorer row opens the same"
    );
    for other in [
        "arn:aws:kafka:us-east-2:123456789012:configuration/conf/c-1",
        "arn:aws:kafka:us-east-2:123456789012:cluster-operation/web/abc-1/op-1",
    ] {
        assert_ne!(
            Resource::from_arn(other).unwrap().kind,
            ResourceKind::MskCluster,
            "{other}"
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::MskCluster));
}

#[test]
fn finder_codecommit_repository_arns_open_by_name() {
    let arn = "arn:aws:codecommit:us-east-2:123456789012:web";
    let repository = Resource::from_arn(arn).unwrap();
    assert_eq!(repository.kind, ResourceKind::CodeCommitRepository);
    let found = (
        repository.id.as_str(),
        repository.name.as_str(),
        repository.region.as_str(),
    );
    assert_eq!(found, ("web", "web", "us-east-2"));
    let indexed = Resource::from_index("codecommit:repository", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        repository,
        "a Resource Explorer row opens the same"
    );
    assert_eq!(
        Resource::from_arn("arn:aws:codecommit:us-east-2:123456789012:web/extra")
            .unwrap()
            .kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::CodeCommitRepository));
}

#[test]
fn finder_iam_policy_arns_open_by_arn() {
    for (arn, name) in [
        ("arn:aws:iam::123456789012:policy/team/deploy", "deploy"),
        (
            "arn:aws:iam::aws:policy/job-function/ViewOnlyAccess",
            "ViewOnlyAccess",
        ),
        ("arn:aws:iam::aws:policy/ReadOnlyAccess", "ReadOnlyAccess"),
    ] {
        let policy = Resource::from_arn(arn).unwrap();
        assert_eq!(policy.kind, ResourceKind::IamPolicy, "{arn}");
        let found = (
            policy.id.as_str(),
            policy.name.as_str(),
            policy.region.as_str(),
        );
        assert_eq!(found, (arn, name, ""));
        let indexed = Resource::from_index("iam:policy", arn, "");
        assert_eq!(
            indexed.unwrap(),
            policy,
            "a Resource Explorer row opens the same"
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::IamPolicy));
}

#[test]
fn finder_guardduty_finding_arns_open_by_their_arn() {
    let arn = "arn:aws:guardduty:us-east-2:123456789012:detector/d1/finding/f1";
    let finding = Resource::from_arn(arn).unwrap();
    assert_eq!(finding.kind, ResourceKind::GuardDutyFinding);
    let found = (
        finding.id.as_str(),
        finding.name.as_str(),
        finding.region.as_str(),
    );
    assert_eq!(found, (arn, "f1", "us-east-2"), "the ID is the ARN");
    let indexed = Resource::from_index("guardduty:finding", arn, "us-east-2");
    assert_eq!(indexed.unwrap(), finding);
    for other in [
        "arn:aws:guardduty:us-east-2:123456789012:detector/d1",
        "arn:aws:guardduty:us-east-2:123456789012:detector/d1/filter/f",
        "arn:aws:guardduty:us-east-2:123456789012:detector/d1/finding/f1/x",
    ] {
        assert_eq!(
            Resource::from_arn(other).unwrap().kind,
            ResourceKind::Reference,
            "{other}"
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::GuardDutyFinding));
    assert_eq!(crate::guardduty::parse_arn(arn), Some(("d1", "f1")));
}

#[test]
fn finder_codedeploy_application_arns_open_by_name() {
    let arn = "arn:aws:codedeploy:us-east-2:123456789012:application:web";
    let application = Resource::from_arn(arn).unwrap();
    assert_eq!(application.kind, ResourceKind::CodeDeployApplication);
    let found = (
        application.id.as_str(),
        application.name.as_str(),
        application.region.as_str(),
    );
    assert_eq!(found, ("web", "web", "us-east-2"));
    let indexed = Resource::from_index("codedeploy:application", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        application,
        "a Resource Explorer row opens the same"
    );
    for other in [
        "arn:aws:codedeploy:us-east-2:123456789012:deploymentgroup:web/prod",
        "arn:aws:codedeploy:us-east-2:123456789012:application:web/prod",
    ] {
        assert_eq!(
            Resource::from_arn(other).unwrap().kind,
            ResourceKind::Reference,
            "{other}"
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::CodeDeployApplication));
}

#[test]
fn finder_managed_instance_arns_open_by_node_id() {
    let arn = "arn:aws:ssm:us-east-2:123456789012:managed-instance/mi-0123456789abcdef0";
    let node = Resource::from_arn(arn).unwrap();
    assert_eq!(node.kind, ResourceKind::ManagedNode);
    let found = (node.id.as_str(), node.name.as_str(), node.region.as_str());
    assert_eq!(
        found,
        ("mi-0123456789abcdef0", "mi-0123456789abcdef0", "us-east-2")
    );
    let indexed = Resource::from_index("ssm:managed-instance", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        node,
        "a Resource Explorer row opens the same"
    );
    let parameter = Resource::from_arn("arn:aws:ssm:us-east-2:123456789012:parameter/db").unwrap();
    assert_eq!(parameter.kind, ResourceKind::Parameter, "parameters stay");
    assert!(!ResourceKind::ALL.contains(&ResourceKind::ManagedNode));
}

#[test]
fn finder_codeartifact_repository_arns_open_by_domain_and_name() {
    let arn = "arn:aws:codeartifact:us-east-2:123456789012:repository/acme/web";
    let repository = Resource::from_arn(arn).unwrap();
    assert_eq!(repository.kind, ResourceKind::CodeArtifactRepository);
    let found = (
        repository.id.as_str(),
        repository.name.as_str(),
        repository.region.as_str(),
    );
    assert_eq!(found, ("acme/web", "acme/web", "us-east-2"));
    let indexed = Resource::from_index("codeartifact:repository", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        repository,
        "a Resource Explorer row opens the same"
    );
    for other in [
        "arn:aws:codeartifact:us-east-2:123456789012:domain/acme",
        "arn:aws:codeartifact:us-east-2:123456789012:package/acme/web/npm/left-pad",
    ] {
        assert_ne!(
            Resource::from_arn(other).unwrap().kind,
            ResourceKind::CodeArtifactRepository,
            "{other}"
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::CodeArtifactRepository));
}

#[test]
fn finder_execution_arns_open_by_arn() {
    let arn = "arn:aws:states:us-east-2:123456789012:execution:orders:run-1";
    let execution = Resource::from_arn(arn).unwrap();
    assert_eq!(execution.kind, ResourceKind::Execution);
    let found = (
        execution.id.as_str(),
        execution.name.as_str(),
        execution.region.as_str(),
    );
    assert_eq!(found, (arn, "orders:run-1", "us-east-2"));
    assert_eq!(ResourceKind::Execution.service(), "states");
    assert_eq!(ResourceKind::Execution.label(), "Execution");
    let indexed = Resource::from_index("states:execution", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        execution,
        "a Resource Explorer row opens the same"
    );
    // The machine of an execution is still its own kind, and so is a machine
    // named like an execution.
    let machine = Resource::from_arn("arn:aws:states:us-east-2:123456789012:stateMachine:orders");
    assert_eq!(machine.unwrap().kind, ResourceKind::StateMachine);
    // Not an execution of a machine: no name, or a part too many.
    for bad in [
        "arn:aws:states:us-east-2:123456789012:execution:orders",
        "arn:aws:states:us-east-2:123456789012:execution:orders:run-1:extra",
        "arn:aws:states:us-east-2:123456789012:execution::run-1",
    ] {
        assert_ne!(
            Resource::from_arn(bad).map(|r| r.kind),
            Some(ResourceKind::Execution),
            "{bad}"
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::Execution));
}

#[test]
fn finder_codeconnections_connection_arns_open_by_arn() {
    for service in ["codeconnections", "codestar-connections"] {
        let arn = format!("arn:aws:{service}:us-east-2:123456789012:connection/aaaa-1111");
        let connection = Resource::from_arn(&arn).unwrap();
        assert_eq!(connection.kind, ResourceKind::CodeConnection, "{service}");
        let found = (
            connection.id.as_str(),
            connection.name.as_str(),
            connection.region.as_str(),
        );
        assert_eq!(found, (arn.as_str(), "aaaa-1111", "us-east-2"));
    }
    let arn = "arn:aws:codeconnections:us-east-2:123456789012:connection/aaaa-1111";
    let indexed = Resource::from_index("codeconnections:connection", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        Resource::from_arn(arn).unwrap(),
        "a Resource Explorer row opens the same"
    );
    assert_eq!(
        Resource::from_arn("arn:aws:codeconnections:us-east-2:123456789012:host/h-1")
            .unwrap()
            .kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::CodeConnection));
}

#[test]
fn finder_ses_identity_arns_open_by_name() {
    for name in ["example.com", "ops@example.org"] {
        let arn = format!("arn:aws:ses:us-east-2:123456789012:identity/{name}");
        let identity = Resource::from_arn(&arn).unwrap();
        assert_eq!(identity.kind, ResourceKind::SesIdentity, "{arn}");
        let found = (
            identity.id.as_str(),
            identity.arn.as_str(),
            identity.region.as_str(),
        );
        assert_eq!(found, (name, arn.as_str(), "us-east-2"));
        let indexed = Resource::from_index("ses:identity", &arn, "us-east-2");
        assert_eq!(
            indexed.unwrap(),
            identity,
            "a Resource Explorer row opens the same"
        );
    }
    let set = "arn:aws:ses:us-east-2:123456789012:configuration-set/default";
    assert_eq!(
        Resource::from_arn(set).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::SesIdentity));
}

#[test]
fn finder_redshift_cluster_arns_open_by_identifier() {
    let arn = "arn:aws:redshift:us-east-2:123456789012:cluster:warehouse";
    let cluster = Resource::from_arn(arn).unwrap();
    assert_eq!(cluster.kind, ResourceKind::RedshiftCluster);
    let found = (
        cluster.id.as_str(),
        cluster.arn.as_str(),
        cluster.region.as_str(),
    );
    assert_eq!(found, ("warehouse", arn, "us-east-2"));
    let indexed = Resource::from_index("redshift:cluster", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        cluster,
        "a Resource Explorer row opens the same"
    );
    let user = "arn:aws:redshift:us-east-2:123456789012:dbuser:warehouse/admin";
    assert_eq!(
        Resource::from_arn(user).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::RedshiftCluster));
}

#[test]
fn finder_glue_job_arns_open_by_name() {
    let arn = "arn:aws:glue:us-east-2:123456789012:job/nightly-etl";
    let job = Resource::from_arn(arn).unwrap();
    assert_eq!(job.kind, ResourceKind::GlueJob);
    let found = (job.id.as_str(), job.arn.as_str(), job.region.as_str());
    assert_eq!(found, ("nightly-etl", arn, "us-east-2"));
    let indexed = Resource::from_index("glue:job", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        job,
        "a Resource Explorer row opens the same"
    );
    let connection = "arn:aws:glue:us-east-2:123456789012:connection/warehouse";
    assert_eq!(
        Resource::from_arn(connection).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::GlueJob));
}

#[test]
fn finder_athena_workgroup_arns_open_by_name() {
    let arn = "arn:aws:athena:us-east-2:123456789012:workgroup/primary";
    let workgroup = Resource::from_arn(arn).unwrap();
    assert_eq!(workgroup.kind, ResourceKind::Workgroup);
    let found = (
        workgroup.id.as_str(),
        workgroup.arn.as_str(),
        workgroup.region.as_str(),
    );
    assert_eq!(found, ("primary", arn, "us-east-2"));
    let indexed = Resource::from_index("athena:workgroup", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        workgroup,
        "a Resource Explorer row opens the same"
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::Workgroup));
}

#[test]
fn finder_opensearch_domain_arns_open_by_name() {
    let arn = "arn:aws:es:us-east-2:123456789012:domain/logs";
    let domain = Resource::from_arn(arn).unwrap();
    assert_eq!(domain.kind, ResourceKind::OpenSearchDomain);
    let found = (
        domain.id.as_str(),
        domain.arn.as_str(),
        domain.region.as_str(),
    );
    assert_eq!(found, ("logs", arn, "us-east-2"));
    let indexed = Resource::from_index("es:domain", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        domain,
        "a Resource Explorer row opens the same"
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::OpenSearchDomain));
}

#[test]
fn finder_web_acl_arns_open_by_id_with_their_name() {
    for (arn, region, resource_type) in [
        (
            "arn:aws:wafv2:us-east-2:123456789012:regional/webacl/api-acl/a1b2",
            "us-east-2",
            "wafv2:regional/webacl",
        ),
        (
            "arn:aws:wafv2:us-east-1:123456789012:global/webacl/site-acl/s1",
            "us-east-1",
            "wafv2:global/webacl",
        ),
    ] {
        let acl = Resource::from_arn(arn).unwrap();
        assert_eq!(acl.kind, ResourceKind::WebAcl, "{arn}");
        let id = arn.rsplit('/').next().unwrap();
        let name = arn.split('/').nth(2).unwrap();
        let found = (
            acl.id.as_str(),
            acl.name.as_str(),
            acl.arn.as_str(),
            acl.region.as_str(),
        );
        assert_eq!(found, (id, name, arn, region));
        let indexed = Resource::from_index(resource_type, arn, region);
        assert_eq!(
            indexed.unwrap(),
            acl,
            "a Resource Explorer row opens the same"
        );
    }
    let ip_set = "arn:aws:wafv2:us-east-2:123456789012:regional/ipset/office/i1";
    assert_eq!(
        Resource::from_arn(ip_set).unwrap().kind,
        ResourceKind::Reference
    );
    let no_id = "arn:aws:wafv2:us-east-2:123456789012:regional/webacl/api-acl";
    assert_eq!(Resource::from_arn(no_id), None, "no ID, no web ACL");
    assert!(!ResourceKind::ALL.contains(&ResourceKind::WebAcl));
}

#[test]
fn finder_firehose_stream_arns_open_by_name() {
    let arn = "arn:aws:firehose:us-east-2:123456789012:deliverystream/orders-to-s3";
    let stream = Resource::from_arn(arn).unwrap();
    assert_eq!(stream.kind, ResourceKind::DeliveryStream);
    let found = (
        stream.id.as_str(),
        stream.arn.as_str(),
        stream.region.as_str(),
    );
    assert_eq!(found, ("orders-to-s3", arn, "us-east-2"));
    let indexed = Resource::from_index("firehose:deliverystream", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        stream,
        "a Resource Explorer row opens the same"
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::DeliveryStream));
}

#[test]
fn finder_build_project_arns_open_by_name() {
    let arn = "arn:aws:codebuild:us-east-2:123456789012:project/web-build";
    let project = Resource::from_arn(arn).unwrap();
    assert_eq!(project.kind, ResourceKind::BuildProject);
    let found = (
        project.id.as_str(),
        project.arn.as_str(),
        project.region.as_str(),
    );
    assert_eq!(found, ("web-build", arn, "us-east-2"));
    let indexed = Resource::from_index("codebuild:project", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        project,
        "a Resource Explorer row opens the same"
    );
    // A build has no view.
    let build = "arn:aws:codebuild:us-east-2:123456789012:build/web-build:1a2b";
    assert_eq!(
        Resource::from_arn(build).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::BuildProject));
}

#[test]
fn finder_pipeline_arns_open_by_name() {
    let arn = "arn:aws:codepipeline:us-east-2:123456789012:web";
    let pipeline = Resource::from_arn(arn).unwrap();
    assert_eq!(pipeline.kind, ResourceKind::Pipeline);
    let found = (
        pipeline.id.as_str(),
        pipeline.arn.as_str(),
        pipeline.region.as_str(),
    );
    assert_eq!(found, ("web", arn, "us-east-2"));
    let indexed = Resource::from_index("codepipeline:pipeline", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        pipeline,
        "a Resource Explorer row opens the same"
    );
    // A webhook has no view.
    let webhook = "arn:aws:codepipeline:us-east-2:123456789012:webhook:github-web";
    assert_eq!(
        Resource::from_arn(webhook).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::Pipeline));
}

#[test]
fn finder_data_stream_arns_open_by_name_and_a_consumer_opens_its_stream() {
    let arn = "arn:aws:kinesis:us-east-2:123456789012:stream/orders";
    let stream = Resource::from_arn(arn).unwrap();
    assert_eq!(stream.kind, ResourceKind::DataStream);
    let found = (
        stream.id.as_str(),
        stream.arn.as_str(),
        stream.region.as_str(),
    );
    assert_eq!(found, ("orders", arn, "us-east-2"));
    let indexed = Resource::from_index("kinesis:stream", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        stream,
        "a Resource Explorer row opens the same"
    );
    let consumer = format!("{arn}/consumer/analytics:1700000000");
    let parent = Resource::from_arn(&consumer).unwrap();
    assert_eq!(
        (parent.kind, parent.id.as_str()),
        (ResourceKind::DataStream, "orders")
    );
    assert_eq!(parent.arn, consumer, "the consumer ARN is kept");
    assert!(!ResourceKind::ALL.contains(&ResourceKind::DataStream));
}

#[test]
fn finder_user_pool_arns_open_by_id() {
    let arn = "arn:aws:cognito-idp:us-east-2:123456789012:userpool/us-east-2_Web123";
    let pool = Resource::from_arn(arn).unwrap();
    assert_eq!(pool.kind, ResourceKind::UserPool);
    let found = (pool.id.as_str(), pool.arn.as_str(), pool.region.as_str());
    assert_eq!(found, ("us-east-2_Web123", arn, "us-east-2"));
    let indexed = Resource::from_index("cognito-idp:userpool", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        pool,
        "a Resource Explorer row opens the same"
    );
    // An identity pool has no view.
    let identity = "arn:aws:cognito-identity:us-east-2:123456789012:identitypool/us-east-2:1a2b";
    assert_eq!(
        Resource::from_arn(identity).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::UserPool));
}

#[test]
fn finder_cache_arns_open_by_name() {
    for (arn, resource_type) in [
        (
            "arn:aws:elasticache:us-east-2:123456789012:replicationgroup:web",
            "elasticache:replicationgroup",
        ),
        (
            "arn:aws:elasticache:us-east-2:123456789012:cluster:web",
            "elasticache:cluster",
        ),
    ] {
        let cache = Resource::from_arn(arn).unwrap();
        assert_eq!(cache.kind, ResourceKind::Cache, "{arn}");
        let found = (cache.id.as_str(), cache.arn.as_str(), cache.region.as_str());
        assert_eq!(found, ("web", arn, "us-east-2"));
        let indexed = Resource::from_index(resource_type, arn, "us-east-2");
        assert_eq!(
            indexed.unwrap(),
            cache,
            "a Resource Explorer row opens the same"
        );
    }
    // A snapshot has no view.
    let snapshot = "arn:aws:elasticache:us-east-2:123456789012:snapshot:web-backup";
    assert_eq!(
        Resource::from_arn(snapshot).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::Cache));
}

#[test]
fn finder_auto_scaling_group_arns_open_by_name() {
    let arn = "arn:aws:autoscaling:us-east-2:123456789012:autoScalingGroup:1a2b-3c4d:autoScalingGroupName/web/blue";
    let group = Resource::from_arn(arn).unwrap();
    assert_eq!(group.kind, ResourceKind::AutoScalingGroup);
    let found = (group.id.as_str(), group.arn.as_str(), group.region.as_str());
    assert_eq!(
        found,
        ("web/blue", arn, "us-east-2"),
        "a name may hold a slash"
    );
    let indexed = Resource::from_index("autoscaling:autoScalingGroup", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        group,
        "a Resource Explorer row opens the same"
    );
    // A launch configuration has no view.
    let lc = "arn:aws:autoscaling:us-east-2:123456789012:launchConfiguration:1a2b:launchConfigurationName/web-lc";
    assert_eq!(
        Resource::from_arn(lc).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::AutoScalingGroup));
}

#[test]
fn finder_distribution_arns_open_by_id_with_no_region() {
    let arn = "arn:aws:cloudfront::123456789012:distribution/EDFDVBD632BHDS5";
    let distribution = Resource::from_arn(arn).unwrap();
    assert_eq!(distribution.kind, ResourceKind::Distribution);
    assert_eq!(
        (
            distribution.id.as_str(),
            distribution.arn.as_str(),
            distribution.region.as_str()
        ),
        ("EDFDVBD632BHDS5", arn, ""),
        "global: the ARN names no Region"
    );
    let indexed = Resource::from_index("cloudfront:distribution", arn, "").unwrap();
    assert_eq!(
        indexed, distribution,
        "a Resource Explorer row opens the same"
    );
    // A streaming distribution or a function has no view.
    for arn in [
        "arn:aws:cloudfront::123456789012:streaming-distribution/EGTXBD79H29TRA8",
        "arn:aws:cloudfront::123456789012:function/web",
    ] {
        assert_eq!(
            Resource::from_arn(arn).unwrap().kind,
            ResourceKind::Reference,
            "{arn}"
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::Distribution));
}

#[test]
fn finder_secret_qualifiers_and_resource_type_are_supported() {
    for q in ["@secretsmanager", "@secrets", "@sm"] {
        let query = SearchQuery::parse(&format!("{q} db")).unwrap();
        assert_eq!(query.kinds, [ResourceKind::Secret], "{q}");
        assert!(query
            .index_query("us-east-2")
            .contains("resourcetype:secretsmanager:secret"));
    }
}

#[test]
fn finder_secret_index_id_is_full_arn_and_name_strips_only_secret_prefix() {
    // Same-named secrets differ only by the random suffix, so the id must be
    // the full ARN; the display name keeps the suffix (never a last-6 strip).
    let arn = "arn:aws:secretsmanager:us-east-2:123456789012:secret:prod/db-AbCdEf";
    let resource = Resource::from_index("secretsmanager:secret", arn, "us-east-2").unwrap();
    assert_eq!(resource.kind, ResourceKind::Secret);
    assert_eq!(resource.kind.service(), "secretsmanager");
    assert_eq!(resource.id, arn);
    assert_eq!(resource.name, "prod/db-AbCdEf");
    assert_eq!(resource.arn, arn);
}

#[test]
fn finder_secret_arns_are_openable_with_arn_as_id() {
    let arn = "arn:aws:secretsmanager:us-east-1:123456789012:secret:prod/db-AbCdEf";
    let secret = Resource::from_arn(arn).unwrap();
    assert_eq!(secret.kind, ResourceKind::Secret);
    assert_eq!(secret.id, arn);
    assert_eq!(secret.name, "prod/db-AbCdEf");
    assert_eq!(secret.arn, arn);
}

#[tokio::test]
async fn secret_finder_stops_at_inventory_cap_and_never_fetches_values() {
    use aws_smithy_http_client::test_util::infallible_client_fn;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let count = Arc::new(AtomicUsize::new(0));
    let requests = count.clone();
    let sdk=aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_secretsmanager::config::SharedCredentialsProvider::new(aws_sdk_secretsmanager::config::Credentials::new("test","test",None,None,"test")))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(infallible_client_fn(move|request|{
            assert!(request.headers()["x-amz-target"].to_str().unwrap().ends_with(".ListSecrets"));
            let body:serde_json::Value=serde_json::from_slice(request.body().bytes().unwrap()).unwrap();
            assert_eq!(body["MaxResults"],100);
            let page=requests.fetch_add(1,Ordering::SeqCst);
            if page>0{assert_eq!(body["NextToken"],format!("page-{page}"));}
            let rows:Vec<_>=(0..100).map(|i|serde_json::json!({"Name":format!("secret-{page}-{i}"),"ARN":format!("arn:aws:secretsmanager:us-east-1:123456789012:secret:secret-{page}-{i}-AbCdEf")})).collect();
            http::Response::builder().status(200).body(serde_json::json!({"SecretList":rows,"NextToken":format!("page-{}",page+1)}).to_string().into_bytes()).unwrap()
        })).build();
    let config = AwsConfig::from_sdk_config(sdk, "us-east-1", "123456789012");
    let (rows, limited) = inventory::fetch(&config, ResourceKind::Secret)
        .await
        .unwrap();
    assert!(limited);
    assert_eq!(rows.len(), 2000);
    assert_eq!(count.load(Ordering::SeqCst), 20);
    assert_eq!(rows[0].id, rows[0].arn);
    assert_eq!(rows[0].name, "secret-0-0");
}

#[test]
fn finder_has_exactly_twenty_two_inventory_kinds_including_state_machine() {
    assert_eq!(ResourceKind::ALL.len(), 22);
    assert!(ResourceKind::ALL.contains(&ResourceKind::StateMachine));
    assert!(!ResourceKind::ALL.contains(&ResourceKind::Reference));
    assert_eq!(ResourceKind::StateMachine.service(), "states");
    assert_eq!(ResourceKind::StateMachine.label(), "State machine");
}

#[test]
fn finder_state_machine_qualifiers_and_resource_type_are_supported() {
    for q in ["@stepfunctions", "@sfn", "@states"] {
        let query = SearchQuery::parse(&format!("{q} orders")).unwrap();
        assert_eq!(query.kinds, [ResourceKind::StateMachine], "{q}");
        assert!(query
            .index_query("us-east-2")
            .contains("resourcetype:states:stateMachine"));
    }
}

#[test]
fn finder_state_machine_index_id_is_full_arn_and_name_strips_prefix() {
    let arn = "arn:aws:states:us-east-2:123456789012:stateMachine:orders";
    let resource = Resource::from_index("states:stateMachine", arn, "us-east-2").unwrap();
    assert_eq!(resource.kind, ResourceKind::StateMachine);
    assert_eq!(resource.kind.service(), "states");
    assert_eq!(resource.id, arn); // full ARN is the row id
    assert_eq!(resource.name, "orders"); // display name strips `stateMachine:`
    assert_eq!(resource.arn, arn);
    // A version/alias-qualified ARN is not a finder target.
    assert!(Resource::from_index(
        "states:stateMachine",
        "arn:aws:states:us-east-2:123456789012:stateMachine:orders:1",
        "us-east-2"
    )
    .is_none());
}

#[test]
fn finder_state_machine_arns_are_openable_and_so_are_execution_arns() {
    let arn = "arn:aws:states:us-east-1:123456789012:stateMachine:orders";
    let sm = Resource::from_arn(arn).unwrap();
    assert_eq!(sm.kind, ResourceKind::StateMachine);
    assert_eq!(sm.id, arn);
    assert_eq!(sm.name, "orders");
    assert_eq!(sm.arn, arn);

    // An execution ARN opens its own page, see `finder_execution_arns_open_by_arn`.
    let execution =
        Resource::from_arn("arn:aws:states:us-east-1:123456789012:execution:orders:run-1").unwrap();
    assert_eq!(execution.kind, ResourceKind::Execution);
}

#[tokio::test]
async fn state_machine_finder_caps_at_inventory_limit_and_lists_only() {
    use aws_smithy_http_client::test_util::infallible_client_fn;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let count = Arc::new(AtomicUsize::new(0));
    let requests = count.clone();
    let sdk = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_sfn::config::SharedCredentialsProvider::new(
            aws_sdk_sfn::config::Credentials::new("test", "test", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(infallible_client_fn(move |request| {
            // Inventory issues ONLY ListStateMachines (never a Describe*).
            assert!(request.headers()["x-amz-target"]
                .to_str()
                .unwrap()
                .ends_with(".ListStateMachines"));
            let body: serde_json::Value =
                serde_json::from_slice(request.body().bytes().unwrap()).unwrap();
            assert_eq!(body["maxResults"], 1000);
            let page = requests.fetch_add(1, Ordering::SeqCst);
            if page > 0 {
                assert_eq!(body["nextToken"], format!("page-{page}"));
            }
            let rows: Vec<_> = (0..1000)
                .map(|i| {
                    serde_json::json!({
                        "name": format!("sm-{page}-{i}"),
                        "stateMachineArn": format!("arn:aws:states:us-east-1:123456789012:stateMachine:sm-{page}-{i}"),
                        "type": "STANDARD",
                        "creationDate": 1_700_000_000
                    })
                })
                .collect();
            http::Response::builder()
                .status(200)
                .body(
                    serde_json::json!({"stateMachines": rows, "nextToken": format!("page-{}", page + 1)})
                        .to_string()
                        .into_bytes(),
                )
                .unwrap()
        }))
        .build();
    let config = AwsConfig::from_sdk_config(sdk, "us-east-1", "123456789012");
    let (rows, limited) = inventory::fetch(&config, ResourceKind::StateMachine)
        .await
        .unwrap();
    assert!(limited);
    assert_eq!(rows.len(), 2000); // INVENTORY_LIMIT, stops before an extra fetch
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert_eq!(rows[0].id, rows[0].arn); // id is the full ARN
    assert_eq!(rows[0].name, "sm-0-0"); // display name
}

#[tokio::test]
async fn bucket_finder_reads_each_bucket_region_and_never_makes_one_up() {
    use aws_smithy_http_client::test_util::infallible_client_fn;
    let sdk = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_s3::config::SharedCredentialsProvider::new(
            aws_sdk_s3::config::Credentials::new("test", "test", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(infallible_client_fn(|request| {
            // Only a paginated ListBuckets returns BucketRegion.
            let query = request.uri().query().unwrap_or_default();
            assert!(query.contains("max-buckets=10000"), "{query}");
            http::Response::builder()
                .status(200)
                .body(
                    "<ListAllMyBucketsResult><Buckets>\
                     <Bucket><Name>logs</Name><BucketRegion>eu-west-1</BucketRegion></Bucket>\
                     <Bucket><Name>old</Name></Bucket>\
                     </Buckets></ListAllMyBucketsResult>"
                        .as_bytes()
                        .to_vec(),
                )
                .unwrap()
        }))
        .build();
    let config = AwsConfig::from_sdk_config(sdk, "us-east-1", "123456789012");
    let (rows, limited) = inventory::fetch(&config, ResourceKind::Bucket)
        .await
        .unwrap();
    assert!(!limited);
    let regions: Vec<_> = rows
        .iter()
        .map(|row| (row.name.as_str(), row.region.as_str()))
        .collect();
    // No Region read stays empty: "global" would send its Event history to
    // US East (N. Virginia), where a bucket elsewhere records nothing.
    assert_eq!(regions, [("logs", "eu-west-1"), ("old", "")]);
    assert_eq!(
        crate::cloudtrail::history_region(&rows[1], "us-east-1"),
        None
    );
}

#[test]
fn finder_batch_job_queue_and_job_arns_open_by_name_and_id() {
    let queue = "arn:aws:batch:us-east-2:123456789012:job-queue/work";
    let resource = Resource::from_arn(queue).unwrap();
    assert_eq!(resource.kind, ResourceKind::BatchJobQueue);
    assert_eq!(
        (resource.id.as_str(), resource.name.as_str()),
        ("work", "work")
    );
    assert_eq!(resource.arn, queue);
    let job = "arn:aws:batch:us-east-2:123456789012:job/1a2b-3c";
    let resource = Resource::from_arn(job).unwrap();
    assert_eq!(resource.kind, ResourceKind::BatchJob);
    assert_eq!(resource.id, "1a2b-3c");
    assert!(
        Resource::from_arn("arn:aws:batch:us-east-2:123456789012:job-definition/run:3")
            .is_none_or(|r| r.kind == ResourceKind::Reference)
    );
    assert_eq!(
        Resource::from_index("batch:job-queue", queue, "us-east-2")
            .unwrap()
            .id,
        "work"
    );
}

#[test]
fn finder_securityhub_finding_arns_open_by_their_id() {
    let arn = "arn:aws:securityhub:us-east-2:123456789012:subscription/aws-foundational-security-best-practices/v/1.0.0/EC2.1/finding/f1";
    let finding = Resource::from_arn(arn).unwrap();
    assert_eq!(finding.kind, ResourceKind::SecurityHubFinding);
    let found = (
        finding.id.as_str(),
        finding.name.as_str(),
        finding.region.as_str(),
    );
    assert_eq!(found, (arn, "f1", "us-east-2"), "the ID is the ARN");
    let indexed = Resource::from_index("securityhub:finding", arn, "us-east-2");
    assert_eq!(indexed.unwrap(), finding);
    for other in [
        "arn:aws:securityhub:us-east-2:123456789012:hub/default",
        "arn:aws:securityhub:us-east-2:123456789012:subscription/cis/v/1.2.0/finding/",
        "arn:aws:securityhub:us-east-2:123456789012:subscription/cis/v/1.2.0/finding/f1/x",
        "arn:aws:securityhub:us-east-2:123456789012:/finding/f1",
    ] {
        assert_eq!(
            Resource::from_arn(other).unwrap().kind,
            ResourceKind::Reference,
            "{other}"
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::SecurityHubFinding));
}

#[test]
fn finder_emr_cluster_arns_open_by_their_id() {
    let arn = "arn:aws:elasticmapreduce:us-east-2:123456789012:cluster/j-2AXXXXXXGAPLF";
    let cluster = Resource::from_arn(arn).unwrap();
    assert_eq!(cluster.kind, ResourceKind::EmrCluster);
    let found = (
        cluster.id.as_str(),
        cluster.name.as_str(),
        cluster.region.as_str(),
    );
    assert_eq!(found, ("j-2AXXXXXXGAPLF", "j-2AXXXXXXGAPLF", "us-east-2"));
    let indexed = Resource::from_index("elasticmapreduce:cluster", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        cluster,
        "a Resource Explorer row opens the same"
    );
    let other = "arn:aws:elasticmapreduce:us-east-2:123456789012:studio/es-1";
    assert_ne!(
        Resource::from_arn(other).unwrap().kind,
        ResourceKind::EmrCluster
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::EmrCluster));
}

#[test]
fn finder_rds_snapshot_arns_open_by_their_identifier() {
    for (arn, id) in [
        (
            "arn:aws:rds:us-east-2:123456789012:snapshot:rds:orders-2024-12-01",
            "rds:orders-2024-12-01",
        ),
        (
            "arn:aws:rds:us-east-2:123456789012:cluster-snapshot:shop-final",
            "shop-final",
        ),
    ] {
        let snapshot = Resource::from_arn(arn).unwrap();
        assert_eq!(snapshot.kind, ResourceKind::RdsSnapshot, "{arn}");
        assert_eq!(
            (
                snapshot.id.as_str(),
                snapshot.name.as_str(),
                snapshot.arn.as_str()
            ),
            (id, id, arn)
        );
    }
    let db = Resource::from_arn("arn:aws:rds:us-east-2:123456789012:db:orders").unwrap();
    assert_eq!(db.kind, ResourceKind::Database, "a DB instance stays one");
    assert!(!ResourceKind::ALL.contains(&ResourceKind::RdsSnapshot));
}

#[test]
fn finder_mq_broker_arns_open_by_their_id_and_show_the_name() {
    let arn = "arn:aws:mq:us-east-2:123456789012:broker:orders:b-1234a5b6";
    let broker = Resource::from_arn(arn).unwrap();
    assert_eq!(broker.kind, ResourceKind::MqBroker);
    assert_eq!(
        (
            broker.id.as_str(),
            broker.name.as_str(),
            broker.region.as_str()
        ),
        ("b-1234a5b6", "orders", "us-east-2")
    );
    let indexed = Resource::from_index("mq:broker", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        broker,
        "a Resource Explorer row opens the same"
    );
    let configuration = "arn:aws:mq:us-east-2:123456789012:configuration:c-1";
    assert_ne!(
        Resource::from_arn(configuration).unwrap().kind,
        ResourceKind::MqBroker
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::MqBroker));
}

#[test]
fn finder_cloudwatch_dashboard_arns_open_by_name_in_no_region() {
    let arn = "arn:aws:cloudwatch::123456789012:dashboard/web";
    let dashboard = Resource::from_arn(arn).unwrap();
    assert_eq!(dashboard.kind, ResourceKind::CloudWatchDashboard);
    assert_eq!(
        (
            dashboard.id.as_str(),
            dashboard.name.as_str(),
            dashboard.region.as_str()
        ),
        ("web", "web", "")
    );
    let alarm = "arn:aws:cloudwatch:us-east-2:123456789012:alarm:hot";
    assert_eq!(Resource::from_arn(alarm).unwrap().kind, ResourceKind::Alarm);
    assert!(!ResourceKind::ALL.contains(&ResourceKind::CloudWatchDashboard));
}

#[test]
fn finder_apprunner_service_arns_open_by_arn_and_show_the_name() {
    let arn = "arn:aws:apprunner:us-east-2:123456789012:service/web/8fe1e10304f84fd2";
    let service = Resource::from_arn(arn).unwrap();
    assert_eq!(service.kind, ResourceKind::AppRunnerService);
    assert_eq!(
        (
            service.id.as_str(),
            service.name.as_str(),
            service.region.as_str()
        ),
        (arn, "web", "us-east-2")
    );
    let indexed = Resource::from_index("apprunner:service", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        service,
        "a Resource Explorer row opens the same"
    );
    for other in [
        "arn:aws:apprunner:us-east-2:123456789012:connection/gh/c1",
        "arn:aws:apprunner:us-east-2:123456789012:vpcconnector/vc/1/y",
    ] {
        assert_ne!(
            Resource::from_arn(other).unwrap().kind,
            ResourceKind::AppRunnerService
        );
    }
    assert!(!ResourceKind::ALL.contains(&ResourceKind::AppRunnerService));
}

#[test]
fn finder_lambda_layer_arns_open_the_layer_by_name() {
    for arn in [
        "arn:aws:lambda:us-east-2:123456789012:layer:deps",
        "arn:aws:lambda:us-east-2:123456789012:layer:deps:3",
    ] {
        let layer = Resource::from_arn(arn).unwrap();
        assert_eq!(layer.kind, ResourceKind::LambdaLayer, "{arn}");
        assert_eq!(
            (layer.id.as_str(), layer.name.as_str(), layer.arn.as_str()),
            ("deps", "deps", arn)
        );
    }
    let function =
        Resource::from_arn("arn:aws:lambda:us-east-2:123456789012:function:web").unwrap();
    assert_eq!(
        function.kind,
        ResourceKind::Function,
        "a function stays one"
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::LambdaLayer));
}

#[test]
fn finder_appsync_api_arns_open_by_their_id() {
    let arn = "arn:aws:appsync:us-east-2:123456789012:apis/abc123";
    let api = Resource::from_arn(arn).unwrap();
    assert_eq!(api.kind, ResourceKind::AppSyncApi);
    assert_eq!(
        (api.id.as_str(), api.name.as_str(), api.region.as_str()),
        ("abc123", "abc123", "us-east-2")
    );
    let indexed = Resource::from_index("appsync:apis", arn, "us-east-2");
    assert_eq!(
        indexed.unwrap(),
        api,
        "a Resource Explorer row opens the same"
    );
    let source = "arn:aws:appsync:us-east-2:123456789012:apis/abc123/datasources/Posts";
    assert_eq!(
        Resource::from_arn(source).unwrap().kind,
        ResourceKind::Reference
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::AppSyncApi));
}

#[test]
fn finder_ecs_task_definition_arns_open_their_family() {
    let arn = "arn:aws:ecs:us-east-2:123456789012:task-definition/web:2";
    let definition = Resource::from_arn(arn).unwrap();
    assert_eq!(definition.kind, ResourceKind::EcsTaskDefinition);
    assert_eq!(
        (
            definition.id.as_str(),
            definition.name.as_str(),
            definition.arn.as_str()
        ),
        ("web", "web", arn)
    );
    let cluster = Resource::from_arn("arn:aws:ecs:us-east-2:123456789012:cluster/prod").unwrap();
    assert_eq!(
        cluster.kind,
        ResourceKind::EcsCluster,
        "a cluster stays one"
    );
    assert!(!ResourceKind::ALL.contains(&ResourceKind::EcsTaskDefinition));
}
