use crate::cloudfront::{Behavior, Distribution, ErrorPage, Invalidation, Origin, OriginGroup};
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

type Respond = fn(&str, &str) -> (u16, String);

/// A client in us-east-2 that answers each request with
/// `respond(path, query)`; it records the method, host, path and query of
/// each.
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
        let (status, answer) = respond(uri.path(), &query);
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
    let (cloudfront, seen) = client(|_, query| (200, page(query)));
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
            security_policy: "TLSv1.2_2021".into(),
            ..Default::default()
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
    let (cloudfront, _) = client(|_, _| (403, DENIED.into()));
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

const ID: &str = "E3WEB";
const ARN: &str = "arn:aws:cloudfront::123456789012:distribution/E3WEB";

/// GetDistribution of `E3WEB`: an S3 origin behind an origin access control
/// and a custom origin whose header holds a secret, a behavior for the API
/// before the default one, a 404 page and standard logging.
fn distribution() -> String {
    format!(
        r#"<?xml version="1.0"?><Distribution {NS}><Id>E3WEB</Id>
<ARN>arn:aws:cloudfront::123456789012:distribution/E3WEB</ARN><Status>Deployed</Status>
<LastModifiedTime>2023-11-14T22:13:20Z</LastModifiedTime><InProgressInvalidationBatches>0</InProgressInvalidationBatches>
<DomainName>d3.cloudfront.net</DomainName><DistributionConfig><CallerReference>r</CallerReference>
<Aliases><Quantity>1</Quantity><Items><CNAME>www.example.com</CNAME></Items></Aliases>
<DefaultRootObject>index.html</DefaultRootObject>
<Origins><Quantity>2</Quantity><Items>
<Origin><Id>site</Id><DomainName>site.s3.us-east-1.amazonaws.com</DomainName><OriginPath></OriginPath><CustomHeaders><Quantity>0</Quantity></CustomHeaders><S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig><OriginAccessControlId>E2OAC</OriginAccessControlId></Origin>
<Origin><Id>api</Id><DomainName>api.example.com</DomainName><OriginPath>/v1</OriginPath><CustomHeaders><Quantity>1</Quantity><Items><OriginCustomHeader><HeaderName>X-Origin-Verify</HeaderName><HeaderValue>s3cr3t</HeaderValue></OriginCustomHeader></Items></CustomHeaders><CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort><OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig><OriginShield><Enabled>true</Enabled><OriginShieldRegion>us-east-2</OriginShieldRegion></OriginShield></Origin>
</Items></Origins>
<OriginGroups><Quantity>1</Quantity><Items><OriginGroup><Id>failover</Id><FailoverCriteria><StatusCodes><Quantity>2</Quantity><Items><StatusCode>500</StatusCode><StatusCode>502</StatusCode></Items></StatusCodes></FailoverCriteria><Members><Quantity>2</Quantity><Items><OriginGroupMember><OriginId>site</OriginId></OriginGroupMember><OriginGroupMember><OriginId>api</OriginId></OriginGroupMember></Items></Members></OriginGroup></Items></OriginGroups>
<DefaultCacheBehavior><TargetOriginId>site</TargetOriginId><ViewerProtocolPolicy>redirect-to-https</ViewerProtocolPolicy><CachePolicyId>658327ea</CachePolicyId></DefaultCacheBehavior>
<CacheBehaviors><Quantity>1</Quantity><Items><CacheBehavior><PathPattern>/api/*</PathPattern><TargetOriginId>api</TargetOriginId><ViewerProtocolPolicy>https-only</ViewerProtocolPolicy><CachePolicyId>4135ea2d</CachePolicyId><OriginRequestPolicyId>b689b0a8</OriginRequestPolicyId><ResponseHeadersPolicyId>67f7725c</ResponseHeadersPolicyId><Compress>true</Compress><AllowedMethods><Quantity>2</Quantity><Items><Method>GET</Method><Method>HEAD</Method></Items></AllowedMethods></CacheBehavior></Items></CacheBehaviors>
<CustomErrorResponses><Quantity>1</Quantity><Items><CustomErrorResponse><ErrorCode>404</ErrorCode><ResponsePagePath>/404.html</ResponsePagePath><ResponseCode>404</ResponseCode><ErrorCachingMinTTL>10</ErrorCachingMinTTL></CustomErrorResponse></Items></CustomErrorResponses>
<Comment>Web site</Comment>
<Logging><Enabled>true</Enabled><IncludeCookies>false</IncludeCookies><Bucket>logs.s3.amazonaws.com</Bucket><Prefix>web/</Prefix></Logging>
<PriceClass>PriceClass_100</PriceClass><Enabled>true</Enabled>
<ViewerCertificate><ACMCertificateArn>arn:aws:acm:us-east-1:123456789012:certificate/c1</ACMCertificateArn><SSLSupportMethod>sni-only</SSLSupportMethod><MinimumProtocolVersion>TLSv1.2_2021</MinimumProtocolVersion></ViewerCertificate>
<Restrictions><GeoRestriction><RestrictionType>whitelist</RestrictionType><Quantity>1</Quantity><Items><Location>US</Location></Items></GeoRestriction></Restrictions>
<WebACLId></WebACLId><HttpVersion>http2and3</HttpVersion><IsIPV6Enabled>true</IsIPV6Enabled><Staging>false</Staging>
</DistributionConfig></Distribution>"#
    )
}

fn tags() -> String {
    format!(
        r#"<?xml version="1.0"?><Tags {NS}><Items><Tag><Key>team</Key><Value>web</Value></Tag><Tag><Key>app</Key><Value>site</Value></Tag></Items></Tags>"#
    )
}

fn invalidations() -> String {
    format!(
        r#"<?xml version="1.0"?><InvalidationList {NS}><Marker></Marker><MaxItems>100</MaxItems><IsTruncated>false</IsTruncated><Quantity>1</Quantity><Items><InvalidationSummary><Id>I2J0</Id><CreateTime>2023-11-14T22:13:20Z</CreateTime><Status>Completed</Status></InvalidationSummary></Items></InvalidationList>"#
    )
}

fn policy_lists(path: &str) -> Option<String> {
    let (list, item) = match path {
        "/2020-05-31/cache-policy" => (
            "CachePolicyList",
            "<CachePolicySummary><Type>managed</Type><CachePolicy><Id>658327ea</Id><LastModifiedTime>2023-11-14T22:13:20Z</LastModifiedTime><CachePolicyConfig><Name>Managed-CachingOptimized</Name><MinTTL>1</MinTTL></CachePolicyConfig></CachePolicy></CachePolicySummary>",
        ),
        "/2020-05-31/origin-request-policy" => (
            "OriginRequestPolicyList",
            "<OriginRequestPolicySummary><Type>custom</Type><OriginRequestPolicy><Id>b689b0a8</Id><LastModifiedTime>2023-11-14T22:13:20Z</LastModifiedTime><OriginRequestPolicyConfig><Name>all-viewer</Name><HeadersConfig><HeaderBehavior>none</HeaderBehavior></HeadersConfig><CookiesConfig><CookieBehavior>none</CookieBehavior></CookiesConfig><QueryStringsConfig><QueryStringBehavior>none</QueryStringBehavior></QueryStringsConfig></OriginRequestPolicyConfig></OriginRequestPolicy></OriginRequestPolicySummary>",
        ),
        "/2020-05-31/response-headers-policy" => (
            "ResponseHeadersPolicyList",
            "<ResponseHeadersPolicySummary><Type>custom</Type><ResponseHeadersPolicy><Id>67f7725c</Id><LastModifiedTime>2023-11-14T22:13:20Z</LastModifiedTime><ResponseHeadersPolicyConfig><Name>security-headers</Name></ResponseHeadersPolicyConfig></ResponseHeadersPolicy></ResponseHeadersPolicySummary>",
        ),
        "/2020-05-31/origin-access-control" => (
            "OriginAccessControlList",
            "<OriginAccessControlSummary><Id>E2OAC</Id><Description></Description><Name>site-oac</Name><SigningProtocol>sigv4</SigningProtocol><SigningBehavior>always</SigningBehavior><OriginAccessControlOriginType>s3</OriginAccessControlOriginType></OriginAccessControlSummary>",
        ),
        _ => return None,
    };
    Some(format!(
        r#"<?xml version="1.0"?><{list} {NS}><MaxItems>100</MaxItems><Quantity>1</Quantity><Items>{item}</Items></{list}>"#
    ))
}

fn page_answer(path: &str, _: &str) -> (u16, String) {
    if let Some(list) = policy_lists(path) {
        return (200, list);
    }
    match path {
        "/2020-05-31/distribution/E3WEB/invalidation" => (200, invalidations()),
        "/2020-05-31/distribution/E3WEB" => (200, distribution()),
        "/2020-05-31/tagging" => (200, tags()),
        _ => (403, DENIED.into()),
    }
}

#[tokio::test]
async fn a_page_reads_the_distribution_and_each_tab_its_tags_never_a_header_value() {
    let (cloudfront, seen) = client(page_answer);
    let mut detail = cloudfront.distribution_details(ID).await.unwrap();
    assert_eq!(
        (&detail.tags, &detail.invalidations),
        (&None, &None),
        "each read by its tab"
    );
    detail.tags = Some(cloudfront.tags(ARN).await);
    detail.invalidations = Some(cloudfront.invalidations(ID).await);
    let d = &detail.distribution;
    assert_eq!(
        (d.id.as_str(), d.arn.as_str(), d.domain_name.as_str()),
        (ID, ARN, "d3.cloudfront.net")
    );
    assert_eq!(d.aliases, ["www.example.com"]);
    assert_eq!(
        d.origins,
        ["site.s3.us-east-1.amazonaws.com", "api.example.com"]
    );
    assert!(d.enabled && d.ipv6 && !d.staging);
    assert_eq!(d.status, "Deployed");
    assert_eq!(d.last_modified, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(
        (d.price_class.as_str(), d.http_version.as_str()),
        ("PriceClass_100", "http2and3")
    );
    assert_eq!(
        d.certificate,
        "arn:aws:acm:us-east-1:123456789012:certificate/c1"
    );
    assert_eq!(detail.default_root_object, "index.html");
    let buckets: Vec<_> = detail.origins.iter().map(|o| o.bucket()).collect();
    assert_eq!(buckets, [Some("site"), None], "a custom origin has none");
    assert_eq!(detail.security_policy, "TLSv1.2_2021");
    assert_eq!(detail.logging, "logs.s3.amazonaws.com/web/");
    assert_eq!(
        detail.origins,
        [
            Origin {
                name: "site".into(),
                domain_name: "site.s3.us-east-1.amazonaws.com".into(),
                kind: "S3".into(),
                access_control: "E2OAC".into(),
                access_control_name: "site-oac".into(),
                ..Default::default()
            },
            Origin {
                name: "api".into(),
                domain_name: "api.example.com".into(),
                path: "/v1".into(),
                kind: "Custom".into(),
                shield_region: "us-east-2".into(),
                protocol: "https-only".into(),
                http_port: Some(80),
                https_port: Some(443),
                ..Default::default()
            },
        ]
    );
    assert_eq!(
        detail.behaviors,
        [
            Behavior {
                precedence: 0,
                path_pattern: "/api/*".into(),
                origin: "api".into(),
                viewer_protocol: "https-only".into(),
                cache_policy: "4135ea2d".into(),
                origin_request_policy: "b689b0a8".into(),
                response_headers_policy: "67f7725c".into(),
                origin_request_policy_name: "all-viewer".into(),
                response_headers_policy_name: "security-headers".into(),
                compress: Some(true),
                allowed_methods: vec!["GET".into(), "HEAD".into()],
                ..Default::default()
            },
            Behavior {
                precedence: 1,
                origin: "site".into(),
                viewer_protocol: "redirect-to-https".into(),
                cache_policy: "658327ea".into(),
                cache_policy_name: "Managed-CachingOptimized".into(),
                ..Default::default()
            },
        ],
        "the default behavior last"
    );
    assert_eq!(
        detail.error_pages,
        [ErrorPage {
            error_code: 404,
            response_page_path: "/404.html".into(),
            response_code: "404".into(),
            min_ttl: Some(10),
        }]
    );
    assert_eq!(
        detail.tags,
        Some(Ok(vec![
            ("app".into(), "site".into()),
            ("team".into(), "web".into())
        ])),
        "by key"
    );
    assert_eq!(
        detail.invalidations,
        Some(Ok(vec![Invalidation {
            id: "I2J0".into(),
            status: "Completed".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
        }]))
    );
    assert_eq!(
        detail.origin_groups,
        [OriginGroup {
            name: "failover".into(),
            members: vec!["site".into(), "api".into()],
            failover_codes: vec![500, 502],
            selection_criteria: String::new(),
        }]
    );
    assert_eq!(detail.geo_restriction, "whitelist");
    assert_eq!(detail.geo_countries, ["US"]);
    assert_eq!(detail.ssl_support_method, "sni-only");
    assert_eq!(detail.include_cookies, Some(false));
    assert_eq!(detail.in_progress_invalidations, 0);
    assert!(
        !format!("{detail:?}").contains("s3cr3t")
            && !format!("{detail:?}").contains("X-Origin-Verify"),
        "no custom header is kept"
    );

    // GetDistribution by ID, the invalidations and the tags by ARN, from the
    // global endpoint.
    let mut seen = seen.lock().unwrap().clone();
    seen.sort();
    // The four policy and access control lists feed the names.
    seen.retain(|request| {
        !request.contains("-policy") && !request.contains("origin-access-control")
    });
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!(
        seen[0].starts_with(
            "GET cloudfront.amazonaws.com /2020-05-31/distribution/E3WEB/invalidation?"
        ),
        "{seen:?}"
    );
    assert_eq!(
        seen[1],
        "GET cloudfront.amazonaws.com /2020-05-31/distribution/E3WEB?"
    );
    assert!(
        seen[2].starts_with("GET cloudfront.amazonaws.com /2020-05-31/tagging?")
            && seen[2].contains(
                "Resource=arn%3Aaws%3Acloudfront%3A%3A123456789012%3Adistribution%2FE3WEB"
            ),
        "{seen:?}"
    );
}

#[tokio::test]
async fn failed_tags_leave_the_page_and_a_failed_read_fails_it() {
    let (cloudfront, _) = client(|path, query| match path {
        "/2020-05-31/tagging" => (403, DENIED.into()),
        _ => page_answer(path, query),
    });
    let detail = cloudfront.distribution_details(ID).await.unwrap();
    assert_eq!(detail.origins.len(), 2, "the rest of the page stays");
    let error = cloudfront.tags(ARN).await.unwrap_err();
    assert!(error.contains("ListTagsForResource"), "{error}");

    let (cloudfront, _) = client(|_, _| (403, DENIED.into()));
    let error = cloudfront
        .distribution_details(ID)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("GetDistribution"), "{error}");
}
