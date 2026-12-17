use crate::config::AwsConfig;
use crate::waf::{
    scope_of, FirewallManagerGroup, WafLogging, WafRule, WebAcl, WebAclDetail, CLOUDFRONT, REGIONAL,
};
use crate::WafClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const API: &str = "arn:aws:wafv2:us-east-2:123456789012:regional/webacl/api-acl/a1";
const SITE: &str = "arn:aws:wafv2:us-east-1:123456789012:global/webacl/site-acl/s1";
const ALB: &str = "arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/app/web/1";
const POOL: &str = "arn:aws:cognito-idp:us-east-2:123456789012:userpool/us-east-2_Web123";
const IP_SET: &str = "arn:aws:wafv2:us-east-2:123456789012:regional/ipset/office/i1";

fn acls(body: &str) -> String {
    if body.contains(r#""Scope":"CLOUDFRONT""#) {
        format!(
            r#"{{"WebACLs":[{{"Name":"site-acl","Id":"s1","ARN":"{SITE}","Description":"Site"}}]}}"#
        )
    } else if body.contains(r#""NextMarker":"m2""#) {
        r#"{"WebACLs":[{"Name":"admin-acl","Id":"d1","ARN":"arn:aws:wafv2:us-east-2:123456789012:regional/webacl/admin-acl/d1"}]}"#.into()
    } else {
        format!(
            r#"{{"WebACLs":[{{"Name":"api-acl","Id":"a1","ARN":"{API}","Description":"API"}}],"NextMarker":"m2"}}"#
        )
    }
}

fn web_acl() -> String {
    format!(
        r#"{{"WebACL":{{"Name":"api-acl","Id":"a1","ARN":"{API}","Description":"API","DefaultAction":{{"Allow":{{}}}},
"Capacity":725,"ManagedByFirewallManager":false,
"TokenDomains":["example.com"],"CaptchaConfig":{{"ImmunityTimeProperty":{{"ImmunityTime":300}}}},
"PreProcessFirewallManagerRuleGroups":[{{"Name":"fms-common","Priority":1,"OverrideAction":{{"Count":{{}}}},"FirewallManagerStatement":{{"ManagedRuleGroupStatement":{{"VendorName":"AWS","Name":"AWSManagedRulesCommonRuleSet"}}}},"VisibilityConfig":{{"SampledRequestsEnabled":true,"CloudWatchMetricsEnabled":true,"MetricName":"fms"}}}}],
"CustomResponseBodies":{{"busy":{{"ContentType":"TEXT_HTML","Content":"<p>busy</p>"}},"a":{{"ContentType":"TEXT_PLAIN","Content":"x"}}}},
"VisibilityConfig":{{"SampledRequestsEnabled":true,"CloudWatchMetricsEnabled":true,"MetricName":"api-acl"}},
"Rules":[
 {{"Name":"rate","Priority":2,"Action":{{"Block":{{"CustomResponse":{{"ResponseCode":429,"CustomResponseBodyKey":"busy"}}}}}},"Statement":{{"RateBasedStatement":{{"Limit":2000,"AggregateKeyType":"IP"}}}},
  "VisibilityConfig":{{"SampledRequestsEnabled":true,"CloudWatchMetricsEnabled":true,"MetricName":"rate"}}}},
 {{"Name":"common","Priority":0,"OverrideAction":{{"None":{{}}}},
  "Statement":{{"ManagedRuleGroupStatement":{{"VendorName":"AWS","Name":"AWSManagedRulesCommonRuleSet"}}}},
  "VisibilityConfig":{{"SampledRequestsEnabled":true,"CloudWatchMetricsEnabled":true,"MetricName":"common"}}}},
 {{"Name":"office","Priority":1,"Action":{{"Allow":{{}}}},"Statement":{{"IPSetReferenceStatement":{{"ARN":"{IP_SET}"}}}},
  "VisibilityConfig":{{"SampledRequestsEnabled":false,"CloudWatchMetricsEnabled":true,"MetricName":"office"}}}}
]}},"LockToken":"t1"}}"#
    )
}

fn resources(body: &str) -> String {
    let arns = if body.contains("APPLICATION_LOAD_BALANCER") {
        format!(r#"["{ALB}"]"#)
    } else if body.contains("COGNITO_USER_POOL") {
        format!(r#"["{POOL}"]"#)
    } else {
        "[]".into()
    };
    format!(r#"{{"ResourceArns":{arns}}}"#)
}

fn denied(operation: &str) -> (u16, String) {
    (
        400,
        format!(
            r#"{{"__type":"WAFAccessDeniedException","Message":"User is not authorized to perform: wafv2:{operation}"}}"#
        ),
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "ListWebACLs" => (200, acls(body)),
        "GetWebACL" => (200, web_acl()),
        "ListResourcesForWebACL" => (200, resources(body)),
        "GetLoggingConfiguration" => (
            200,
            format!(
                r#"{{"LoggingConfiguration":{{"ResourceArn":"{API}","LogDestinationConfigs":["arn:aws:logs:us-east-2:123456789012:log-group:aws-waf-logs-api"],"RedactedFields":[{{"UriPath":{{}}}},{{"SingleHeader":{{"Name":"cookie"}}}}],"LoggingFilter":{{"DefaultBehavior":"KEEP","Filters":[{{"Behavior":"DROP","Requirement":"MEETS_ANY","Conditions":[{{"ActionCondition":{{"Action":"ALLOW"}}}}]}}]}}}}}}"#
            ),
        ),
        "ListTagsForResource" => (
            200,
            format!(r#"{{"TagInfoForResource":{{"ResourceARN":"{API}","TagList":[{{"Key":"team","Value":"api"}},{{"Key":"app","Value":"shop"}}]}}}}"#),
        ),
        // CloudFront answers in XML.
        "distributionsByWebACLId" => (
            200,
            r#"<?xml version="1.0"?><DistributionList xmlns="http://cloudfront.amazonaws.com/doc/2020-05-31/"><Marker></Marker><MaxItems>100</MaxItems><IsTruncated>false</IsTruncated><Quantity>1</Quantity><Items><DistributionSummary><Id>E2WEB</Id><ARN>arn:aws:cloudfront::123456789012:distribution/E2WEB</ARN><Status>Deployed</Status><LastModifiedTime>2023-11-14T22:13:20Z</LastModifiedTime><DomainName>e2web.cloudfront.net</DomainName><Aliases><Quantity>0</Quantity></Aliases><Origins><Quantity>0</Quantity><Items></Items></Origins><DefaultCacheBehavior><TargetOriginId>o</TargetOriginId><ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy></DefaultCacheBehavior><CacheBehaviors><Quantity>0</Quantity></CacheBehaviors><CustomErrorResponses><Quantity>0</Quantity></CustomErrorResponses><Comment></Comment><PriceClass>PriceClass_All</PriceClass><Enabled>true</Enabled><ViewerCertificate/><Restrictions><GeoRestriction><RestrictionType>none</RestrictionType><Quantity>0</Quantity></GeoRestriction></Restrictions><WebACLId>arn:aws:wafv2:us-east-1:123456789012:global/webacl/site-acl/s1</WebACLId><HttpVersion>http2</HttpVersion><IsIPV6Enabled>true</IsIPV6Enabled><Staging>false</Staging></DistributionSummary></Items></DistributionList>"#.into(),
        ),
        other => denied(other),
    }
}

/// A client in us-east-2 that answers each operation and body with
/// `respond`; it records each call as `host operation body`.
fn client(respond: fn(&str, &str) -> (u16, String)) -> (WafClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().to_string();
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("AWSWAF_20190729."))
            .map(str::to_string)
            .unwrap_or_else(|| {
                let path = uri.split("://").nth(1).unwrap_or_default();
                path.split('/').nth(2).unwrap_or_default().to_string()
            });
        let host = uri.split('/').nth(2).unwrap_or_default().to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock()
            .unwrap()
            .push(format!("{host} {operation} {body}"));
        let (status, answer) = respond(&operation, &body);
        let kind = if answer.starts_with('<') {
            "text/xml"
        } else {
            "application/x-amz-json-1.1"
        };
        http::Response::builder()
            .status(status)
            .header("content-type", kind)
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
    (WafClient::new(config), seen)
}

fn acl(name: &str, id: &str, arn: &str, scope: &str) -> WebAcl {
    WebAcl {
        name: name.into(),
        id: id.into(),
        arn: arn.into(),
        description: String::new(),
        scope: scope.into(),
    }
}

#[tokio::test]
async fn web_acls_are_every_regional_page_then_cloudfront_by_name() {
    let (waf, seen) = client(answer);
    let acls = waf.list_web_acls().await.unwrap();
    let found: Vec<(&str, &str)> = acls
        .iter()
        .map(|a| (a.name.as_str(), a.scope.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("admin-acl", REGIONAL),
            ("api-acl", REGIONAL),
            ("site-acl", CLOUDFRONT)
        ]
    );
    assert_eq!(acls[1].description, "API");
    let seen = seen.lock().unwrap().clone();
    let global: Vec<&String> = seen.iter().filter(|c| c.contains("CLOUDFRONT")).collect();
    assert_eq!(global.len(), 1, "{seen:?}");
    assert!(
        global[0].starts_with("wafv2.us-east-1."),
        "CloudFront ACLs live in us-east-1: {global:?}"
    );
    assert!(seen
        .iter()
        .filter(|c| c.contains("REGIONAL"))
        .all(|c| c.starts_with("wafv2.us-east-2.")));
}

/// The page of the web ACL `acl`, then the own read of each of its tabs.
async fn with_tabs(waf: &WafClient, acl: &WebAcl) -> WebAclDetail {
    let mut detail = waf.web_acl_details(acl).await.unwrap();
    detail.resources = Some(waf.resources(acl).await);
    detail.logging = Some(waf.logging_config(acl).await);
    detail.tags = Some(waf.tags(acl).await);
    detail
}

#[tokio::test]
async fn a_regional_page_reads_its_rules_and_each_tab_its_resources_and_tags() {
    let (waf, seen) = client(answer);
    let api = acl("api-acl", "a1", API, REGIONAL);
    let detail = waf.web_acl_details(&api).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the web ACL alone");
    assert_eq!((&detail.resources, &detail.tags), (&None, &None));
    let detail = with_tabs(&waf, &api).await;
    assert_eq!(detail.acl.description, "API");
    assert_eq!(detail.default_action, "Allow");
    assert_eq!(detail.capacity, 725);
    assert_eq!(detail.metric, "api-acl");
    assert_eq!(detail.sampled_requests, Some(true));
    assert_eq!(detail.metrics_enabled, Some(true));
    assert_eq!(detail.token_domains, ["example.com"]);
    assert_eq!(
        detail.firewall_manager_groups,
        [FirewallManagerGroup {
            position: "First".into(),
            priority: 1,
            name: "fms-common".into(),
            action: "Override to count".into(),
            kind: "AWS AWSManagedRulesCommonRuleSet".into(),
        }]
    );
    assert_eq!(detail.captcha_immunity, Some(300));
    assert_eq!(detail.challenge_immunity, None);
    assert_eq!(
        detail.custom_response_bodies,
        [
            ("a".to_string(), "TEXT_PLAIN".to_string()),
            ("busy".to_string(), "TEXT_HTML".to_string())
        ],
        "by key"
    );
    assert_eq!(
        detail.logging,
        Some(Ok(WafLogging {
            destinations: vec![
                "arn:aws:logs:us-east-2:123456789012:log-group:aws-waf-logs-api".into()
            ],
            redacted_fields: vec!["URI path".into(), "Single header: cookie".into()],
            filtering: "Keep, 1 filter".into(),
        }))
    );
    assert_eq!(
        detail.rules,
        [
            WafRule {
                priority: 0,
                name: "common".into(),
                action: "Use rule actions".into(),
                kind: "AWS AWSManagedRulesCommonRuleSet".into(),
                reference: String::new(),
                custom_response: String::new(),
            },
            WafRule {
                priority: 1,
                name: "office".into(),
                action: "Allow".into(),
                kind: "IP set".into(),
                reference: IP_SET.into(),
                custom_response: String::new(),
            },
            WafRule {
                priority: 2,
                name: "rate".into(),
                action: "Block".into(),
                kind: "Rate-based, 2000 requests".into(),
                reference: String::new(),
                custom_response: "429 (busy)".into(),
            },
        ],
        "by priority"
    );
    assert_eq!(
        detail.resources,
        Some(Ok(vec![ALB.to_string(), POOL.to_string()]))
    );
    let tags = vec![("app".into(), "shop".into()), ("team".into(), "api".into())];
    assert_eq!(detail.tags, Some(Ok(tags)));
    let seen = seen.lock().unwrap().clone();
    let types = seen
        .iter()
        .filter(|c| c.contains("ListResourcesForWebACL"))
        .count();
    assert_eq!(types, 5, "each regional resource type: {seen:?}");
    assert!(
        seen.iter()
            .all(|c| !c.contains("Update") && !c.contains("Associate")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn a_cloudfront_page_lists_its_distributions() {
    let (waf, seen) = client(answer);
    let detail = with_tabs(&waf, &acl("site-acl", "s1", SITE, CLOUDFRONT)).await;
    assert_eq!(
        detail.resources,
        Some(Ok(vec![
            "arn:aws:cloudfront::123456789012:distribution/E2WEB".to_string()
        ]))
    );
    let seen = seen.lock().unwrap().clone();
    let get = seen.iter().find(|c| c.contains("GetWebACL")).unwrap();
    assert!(
        get.starts_with("wafv2.us-east-1.") && get.contains(r#""Scope":"CLOUDFRONT""#),
        "{get}"
    );
}

#[tokio::test]
async fn a_failed_section_keeps_the_page_and_a_denied_read_fails_it() {
    let (waf, _) = client(|operation, body| match operation {
        "ListResourcesForWebACL" | "ListTagsForResource" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = with_tabs(&waf, &acl("api-acl", "a1", API, REGIONAL)).await;
    assert_eq!(detail.rules.len(), 3, "the rest stays");
    let error = detail.resources.unwrap().unwrap_err();
    assert!(error.starts_with("WAF ListResourcesForWebACL"), "{error}");
    let error = detail.tags.unwrap().unwrap_err();
    assert!(error.starts_with("WAF ListTagsForResource"), "{error}");

    let (waf, _) = client(|operation, _| denied(operation));
    let error = waf.list_web_acls().await.unwrap_err().to_string();
    assert!(
        error.starts_with("WAF ListWebACLs") && error.contains("not authorized"),
        "{error}"
    );
}

#[tokio::test]
async fn logging_names_its_destinations_and_none_when_off() {
    let group = "arn:aws:logs:us-east-2:123456789012:log-group:aws-waf-logs-api";
    let (waf, seen) = client(|operation, _| match operation {
        "GetLoggingConfiguration" => (
            200,
            format!(
                r#"{{"LoggingConfiguration":{{"ResourceArn":"{API}","LogDestinationConfigs":["arn:aws:logs:us-east-2:123456789012:log-group:aws-waf-logs-api"]}}}}"#
            ),
        ),
        other => denied(other),
    });
    let api = acl("api-acl", "a1", API, REGIONAL);
    assert_eq!(waf.logging(&api).await, Ok(vec![group.to_string()]));
    let seen = seen.lock().unwrap().clone();
    assert!(seen[0].contains(API), "{seen:?}");

    let (waf, _) = client(|operation, _| match operation {
        "GetLoggingConfiguration" => (
            400,
            r#"{"__type":"WAFNonexistentItemException","Message":"not found"}"#.into(),
        ),
        other => denied(other),
    });
    assert_eq!(waf.logging(&api).await, Ok(vec![]), "logging off");
    let (waf, _) = client(|operation, _| denied(operation));
    let error = waf.logging(&api).await.unwrap_err();
    assert!(error.starts_with("WAF GetLoggingConfiguration"), "{error}");
}

#[test]
fn a_global_arn_is_a_cloudfront_web_acl() {
    assert_eq!(scope_of(SITE), CLOUDFRONT);
    assert_eq!(scope_of(API), REGIONAL);
    assert_eq!(
        scope_of("arn:aws:wafv2:us-east-1:1:regional/webacl/global/x"),
        REGIONAL
    );
}
