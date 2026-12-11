use crate::cloudfront::Distribution;
use crate::config::AwsConfig;
use crate::CloudFrontClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const NS: &str = r#"xmlns="http://cloudfront.amazonaws.com/doc/2020-05-31/""#;

const DENIED: &str = r#"<?xml version="1.0"?><ErrorResponse xmlns="http://cloudfront.amazonaws.com/doc/2020-05-31/"><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>User is not authorized to perform: cloudfront:ListDistributions</Message></Error><RequestId>1</RequestId></ErrorResponse>"#;

/// A web site on an S3 origin with two names, an ACM certificate and a web
/// ACL, still deploying.
const WEB: &str = r#"<DistributionSummary><Id>E3WEB</Id>
<ARN>arn:aws:cloudfront::123456789012:distribution/E3WEB</ARN><Status>InProgress</Status>
<LastModifiedTime>2023-11-14T22:13:20.000Z</LastModifiedTime><DomainName>d3.cloudfront.net</DomainName>
<Aliases><Quantity>2</Quantity><Items><CNAME>www.example.com</CNAME><CNAME>example.com</CNAME></Items></Aliases>
<Origins><Quantity>2</Quantity><Items>
<Origin><Id>site</Id><DomainName>site.s3.us-east-1.amazonaws.com</DomainName><OriginPath></OriginPath><CustomHeaders><Quantity>0</Quantity></CustomHeaders><S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig></Origin>
<Origin><Id>api</Id><DomainName>api.example.com</DomainName><OriginPath></OriginPath><CustomHeaders><Quantity>0</Quantity></CustomHeaders></Origin>
</Items></Origins>
<CacheBehaviors><Quantity>0</Quantity></CacheBehaviors><CustomErrorResponses><Quantity>0</Quantity></CustomErrorResponses>
<Comment>Web site</Comment><PriceClass>PriceClass_100</PriceClass><Enabled>true</Enabled>
<ViewerCertificate><ACMCertificateArn>arn:aws:acm:us-east-1:123456789012:certificate/c1</ACMCertificateArn><SSLSupportMethod>sni-only</SSLSupportMethod><MinimumProtocolVersion>TLSv1.2_2021</MinimumProtocolVersion><CertificateSource>acm</CertificateSource></ViewerCertificate>
<Restrictions><GeoRestriction><RestrictionType>none</RestrictionType><Quantity>0</Quantity></GeoRestriction></Restrictions>
<WebACLId>arn:aws:wafv2:us-east-1:123456789012:global/webacl/web/1</WebACLId><HttpVersion>http2and3</HttpVersion>
<IsIPV6Enabled>true</IsIPV6Enabled><Staging>false</Staging></DistributionSummary>"#;

/// A disabled staging distribution on the default certificate.
const STAGING: &str = r#"<DistributionSummary><Id>E1STG</Id>
<ARN>arn:aws:cloudfront::123456789012:distribution/E1STG</ARN><Status>Deployed</Status>
<LastModifiedTime>2023-11-14T23:13:20Z</LastModifiedTime><DomainName>d1.cloudfront.net</DomainName>
<Aliases><Quantity>0</Quantity></Aliases>
<Origins><Quantity>1</Quantity><Items><Origin><Id>o</Id><DomainName>origin.example.com</DomainName></Origin></Items></Origins>
<Comment></Comment><PriceClass>PriceClass_All</PriceClass><Enabled>false</Enabled>
<ViewerCertificate><CloudFrontDefaultCertificate>true</CloudFrontDefaultCertificate></ViewerCertificate>
<WebACLId></WebACLId><HttpVersion>http2</HttpVersion><IsIPV6Enabled>false</IsIPV6Enabled><Staging>true</Staging></DistributionSummary>"#;

/// Two pages: the first names the second with its marker.
fn page(query: &str) -> String {
    let (items, more) = if query.contains("Marker=E2") {
        (
            // The SDK fails a summary with no enum fields; the rest may go.
            "<DistributionSummary><Id>E2BARE</Id><PriceClass>None</PriceClass><HttpVersion>http1.1</HttpVersion></DistributionSummary>".to_string(),
            "<IsTruncated>false</IsTruncated>",
        )
    } else {
        (
            format!("{WEB}{STAGING}"),
            "<IsTruncated>true</IsTruncated><NextMarker>E2</NextMarker>",
        )
    };
    format!(
        r#"<?xml version="1.0"?><DistributionList {NS}><Marker></Marker>{more}<MaxItems>100</MaxItems><Quantity>1</Quantity><Items>{items}</Items></DistributionList>"#
    )
}

type Respond = fn(&str) -> (u16, String);

/// A client in us-east-2 that answers each request with `respond(query)`;
/// it records the method, host, path and query of each.
fn client(respond: Respond) -> (CloudFrontClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri();
        let query = uri.query().unwrap_or_default().to_string();
        log.lock().unwrap().push(format!(
            "{} {} {}?{query}",
            request.method(),
            uri.host().unwrap_or_default(),
            uri.path()
        ));
        let (status, answer) = respond(&query);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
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
    let client = CloudFrontClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-2",
        "123456789012",
    ));
    (client, seen)
}

#[tokio::test]
async fn every_page_of_distributions_reads_from_the_global_endpoint_by_id() {
    let (cloudfront, seen) = client(|query| (200, page(query)));
    let distributions = cloudfront.list_distributions().await.unwrap();
    let ids: Vec<_> = distributions.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["E1STG", "E2BARE", "E3WEB"], "by ID");

    assert_eq!(
        distributions[2],
        Distribution {
            id: "E3WEB".into(),
            arn: "arn:aws:cloudfront::123456789012:distribution/E3WEB".into(),
            domain_name: "d3.cloudfront.net".into(),
            aliases: vec!["www.example.com".into(), "example.com".into()],
            origins: vec![
                "site.s3.us-east-1.amazonaws.com".into(),
                "api.example.com".into()
            ],
            comment: "Web site".into(),
            status: "InProgress".into(),
            enabled: true,
            last_modified: "2023-11-14 22:13:20 (UTC)".into(),
            price_class: "PriceClass_100".into(),
            http_version: "http2and3".into(),
            ipv6: true,
            staging: false,
            web_acl: "arn:aws:wafv2:us-east-1:123456789012:global/webacl/web/1".into(),
            certificate: "arn:aws:acm:us-east-1:123456789012:certificate/c1".into(),
        }
    );
    let staging = &distributions[0];
    assert!(!staging.enabled && staging.staging && !staging.ipv6);
    assert_eq!(staging.status, "Deployed");
    assert_eq!(staging.last_modified, "2023-11-14 23:13:20 (UTC)");
    assert_eq!(staging.price_class, "PriceClass_All");
    assert!(staging.aliases.is_empty() && staging.comment.is_empty());
    assert_eq!(staging.origins, ["origin.example.com"]);
    assert_eq!(staging.certificate, "", "the default certificate");
    assert_eq!(staging.web_acl, "");
    // A field the API did not return stays unread, never a made-up date.
    assert_eq!(
        distributions[1],
        Distribution {
            id: "E2BARE".into(),
            price_class: "None".into(),
            http_version: "http1.1".into(),
            ..Default::default()
        }
    );

    // Only ListDistributions, 100 a call, the second from the first's marker,
    // at the global endpoint although the Region is us-east-2.
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    for request in &seen {
        assert!(
            request.starts_with("GET cloudfront.amazonaws.com /2020-05-31/distribution?"),
            "{seen:?}"
        );
        assert!(request.contains("MaxItems=100"), "{seen:?}");
    }
    assert!(seen[1].contains("Marker=E2"), "{seen:?}");
}

#[tokio::test]
async fn a_denied_read_fails_the_list() {
    let (cloudfront, _) = client(|_| (403, DENIED.into()));
    let error = cloudfront
        .list_distributions()
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("ListDistributions") && error.contains("not authorized"),
        "{error}"
    );
}
