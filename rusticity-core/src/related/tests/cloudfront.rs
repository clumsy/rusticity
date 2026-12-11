//! Related resources of a CloudFront distribution: its certificate and web
//! ACL, the buckets and load balancers of its origins, its logging bucket
//! and the functions of its behaviors.
use super::*;
use crate::related::{elb_region, s3_bucket};

const ID: &str = "E3WEB";
const NS: &str = r#"xmlns="http://cloudfront.amazonaws.com/doc/2020-05-31/""#;
const ELB_NS: &str = r#"xmlns="http://elasticloadbalancing.amazonaws.com/doc/2015-12-01/""#;
const LB: &str = "arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/web/1";
const EDGE: &str = "arn:aws:lambda:us-east-1:123456789012:function:edge-auth:3";

fn origin(id: &str, domain: &str, custom: bool) -> String {
    let config = if custom {
        "<CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort><OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>"
    } else {
        "<S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>"
    };
    format!("<Origin><Id>{id}</Id><DomainName>{domain}</DomainName>{config}</Origin>")
}

/// The same Lambda@Edge function on the default behavior and another one.
fn behavior(path: Option<&str>) -> String {
    let edge = format!(
        "<LambdaFunctionAssociations><Quantity>1</Quantity><Items><LambdaFunctionAssociation><LambdaFunctionARN>{EDGE}</LambdaFunctionARN><EventType>viewer-request</EventType></LambdaFunctionAssociation></Items></LambdaFunctionAssociations>"
    );
    let rewrite = "<FunctionAssociations><Quantity>1</Quantity><Items><FunctionAssociation><FunctionARN>arn:aws:cloudfront::123456789012:function/rewrite</FunctionARN><EventType>viewer-request</EventType></FunctionAssociation></Items></FunctionAssociations>";
    match path {
        None => format!(
            "<DefaultCacheBehavior><TargetOriginId>site</TargetOriginId><ViewerProtocolPolicy>https-only</ViewerProtocolPolicy>{edge}{rewrite}</DefaultCacheBehavior>"
        ),
        Some(path) => format!(
            "<CacheBehaviors><Quantity>1</Quantity><Items><CacheBehavior><PathPattern>{path}</PathPattern><TargetOriginId>api</TargetOriginId><ViewerProtocolPolicy>https-only</ViewerProtocolPolicy>{edge}</CacheBehavior></Items></CacheBehaviors>"
        ),
    }
}

fn distribution() -> String {
    let origins = [
        origin("site", "site.s3.us-east-1.amazonaws.com", false),
        origin("old", "old.bucket.s3.amazonaws.com", false),
        origin("web", "web.s3-website-us-east-1.amazonaws.com", true),
        origin(
            "alb",
            "dualstack.web-1234.us-east-1.elb.amazonaws.com",
            true,
        ),
        origin("nlb", "edge-abc.elb.us-west-2.amazonaws.com", true),
        origin("api", "api.example.com", true),
    ]
    .concat();
    format!(
        r#"<?xml version="1.0"?><Distribution {NS}><Id>{ID}</Id><ARN>arn:aws:cloudfront::123456789012:distribution/{ID}</ARN>
<Status>Deployed</Status><LastModifiedTime>2023-11-14T22:13:20Z</LastModifiedTime><InProgressInvalidationBatches>0</InProgressInvalidationBatches>
<DomainName>d3.cloudfront.net</DomainName><DistributionConfig><CallerReference>r</CallerReference>
<Origins><Quantity>6</Quantity><Items>{origins}</Items></Origins>{default}{behaviors}<Comment></Comment>
<Logging><Enabled>true</Enabled><IncludeCookies>false</IncludeCookies><Bucket>logs.s3.amazonaws.com</Bucket><Prefix>web/</Prefix></Logging>
<Enabled>true</Enabled>
<ViewerCertificate><ACMCertificateArn>arn:aws:acm:us-east-1:123456789012:certificate/c1</ACMCertificateArn><SSLSupportMethod>sni-only</SSLSupportMethod></ViewerCertificate>
<WebACLId>arn:aws:wafv2:us-east-1:123456789012:global/webacl/web/1</WebACLId>
</DistributionConfig></Distribution>"#,
        default = behavior(None),
        behaviors = behavior(Some("/api/*")),
    )
}

fn load_balancers() -> String {
    format!(
        r#"<DescribeLoadBalancersResponse {ELB_NS}><DescribeLoadBalancersResult><LoadBalancers>
<member><LoadBalancerArn>arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/other/2</LoadBalancerArn><DNSName>other-5678.us-east-1.elb.amazonaws.com</DNSName></member>
<member><LoadBalancerArn>{LB}</LoadBalancerArn><DNSName>web-1234.us-east-1.elb.amazonaws.com</DNSName></member>
</LoadBalancers></DescribeLoadBalancersResult><ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></DescribeLoadBalancersResponse>"#
    )
}

/// Discover what the distribution uses; every call as `host path`.
async fn discover_with(denied: bool) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let host = request.uri().host().unwrap_or_default().to_string();
        let path = request.uri().path().to_string();
        seen.lock().unwrap().push(format!("{host} {path}"));
        let (status, answer) = match host.as_str() {
            _ if denied => (
                403,
                format!(
                    r#"<?xml version="1.0"?><ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>User is not authorized to perform: cloudfront:GetDistribution</Message></Error><RequestId>1</RequestId></ErrorResponse>"#
                ),
            ),
            "cloudfront.amazonaws.com" => (200, distribution()),
            _ => (200, load_balancers()),
        };
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(&format!(
        "arn:aws:cloudfront::123456789012:distribution/{ID}"
    ))
    .unwrap();
    assert_eq!(source.kind, ResourceKind::Distribution);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

#[test]
fn distributions_have_related_resources() {
    assert!(supported(ResourceKind::Distribution));
}

#[test]
fn s3_and_elb_domains_name_their_bucket_and_region() {
    for (domain, bucket) in [
        ("site.s3.amazonaws.com", Some("site")),
        ("site.s3.us-east-1.amazonaws.com", Some("site")),
        ("old.bucket.s3-us-west-2.amazonaws.com", Some("old.bucket")),
        ("web.s3-website-us-east-1.amazonaws.com", Some("web")),
        ("web.s3-website.eu-west-1.amazonaws.com", Some("web")),
        ("site.s3.cn-north-1.amazonaws.com.cn", Some("site")),
        ("s3.amazonaws.com", None),
        ("api.example.com", None),
        ("web-1234.us-east-1.elb.amazonaws.com", None),
    ] {
        assert_eq!(s3_bucket(domain), bucket, "{domain}");
    }
    for (domain, region) in [
        ("web-1234.us-east-1.elb.amazonaws.com", Some("us-east-1")),
        (
            "dualstack.internal-web-1.eu-west-1.elb.amazonaws.com",
            Some("eu-west-1"),
        ),
        ("edge-abc.elb.us-west-2.amazonaws.com", Some("us-west-2")),
        ("elb.amazonaws.com", None),
        ("site.s3.amazonaws.com", None),
    ] {
        assert_eq!(elb_region(domain), region, "{domain}");
    }
}

#[tokio::test]
async fn a_distribution_names_what_it_uses_each_once() {
    let (resources, warnings, calls) = discover_with(false).await;
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.id.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Certificate, "c1"),
            (ResourceKind::Reference, "global/webacl/web/1"),
            (ResourceKind::Bucket, "site"),
            (ResourceKind::Bucket, "old.bucket"),
            (ResourceKind::Bucket, "web"),
            (ResourceKind::Bucket, "logs"),
            (ResourceKind::LoadBalancer, LB),
            (ResourceKind::Function, "edge-auth"),
            (ResourceKind::Reference, "function/rewrite"),
        ],
        "no custom origin, the function once"
    );
    assert_eq!(
        warnings,
        ["The load balancer of origin edge-abc.elb.us-west-2.amazonaws.com is in us-west-2: look it up there"]
    );
    assert_eq!(
        calls,
        [
            format!("cloudfront.amazonaws.com /2020-05-31/distribution/{ID}"),
            "elasticloadbalancing.us-east-1.amazonaws.com /".to_string(),
        ],
        "the load balancers of this Region once"
    );
}

#[tokio::test]
async fn a_denied_read_says_so() {
    let (resources, warnings, _) = discover_with(true).await;
    assert!(resources.is_empty());
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("GetDistribution") && w.contains("not authorized")),
        "{warnings:?}"
    );
}
