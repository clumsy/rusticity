use crate::config::AwsConfig;
use crate::route53::{Alias, HostedZone, HostedZoneDetail, Record, Routing};
use crate::Route53Client;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const NS: &str = r#"xmlns="https://route53.amazonaws.com/doc/2013-04-01/""#;

fn denied(action: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>User is not authorized to perform: route53:{action}</Message></Error><RequestId>1</RequestId></ErrorResponse>"#
    )
}

/// Two pages of zones: an advanced public zone and a private zone Cloud Map
/// created, then a standard zone with no description.
fn zones(query: &str) -> String {
    let (zones, more) = if query.contains("marker=Z2") {
        (
            r#"<HostedZone><Id>/hostedzone/Z2</Id><Name>a.example.</Name><CallerReference>r2</CallerReference><Config><PrivateZone>false</PrivateZone><HostedZoneTier>STANDARD</HostedZoneTier></Config><ResourceRecordSetCount>2</ResourceRecordSetCount></HostedZone>"#,
            "<IsTruncated>false</IsTruncated>",
        )
    } else {
        (
            r#"<HostedZone><Id>/hostedzone/Z1</Id><Name>web.example.</Name><CallerReference>r1</CallerReference><Config><Comment>Web team</Comment><PrivateZone>false</PrivateZone><HostedZoneTier>ADVANCED</HostedZoneTier></Config><ResourceRecordSetCount>7</ResourceRecordSetCount><Features><AcceleratedRecoveryStatus>DISABLED</AcceleratedRecoveryStatus><ChangeHistory><Status>ENABLED</Status></ChangeHistory></Features></HostedZone><HostedZone><Id>/hostedzone/Z3</Id><Name>svc.internal.</Name><CallerReference>r3</CallerReference><Config><PrivateZone>true</PrivateZone><HostedZoneTier>STANDARD</HostedZoneTier></Config><ResourceRecordSetCount>3</ResourceRecordSetCount><LinkedService><ServicePrincipal>servicediscovery.amazonaws.com</ServicePrincipal></LinkedService><Features><PublicDNSFallbackStatus>DISABLED</PublicDNSFallbackStatus></Features></HostedZone>"#,
            "<IsTruncated>true</IsTruncated><NextMarker>Z2</NextMarker>",
        )
    };
    format!(
        r#"<?xml version="1.0"?><ListHostedZonesResponse {NS}><HostedZones>{zones}</HostedZones>{more}<MaxItems>100</MaxItems><Marker></Marker></ListHostedZonesResponse>"#
    )
}

const ZONE: &str = r#"<HostedZone><Id>/hostedzone/Z1</Id><Name>web.example.</Name><CallerReference>r1</CallerReference><Config><Comment>Web team</Comment><PrivateZone>false</PrivateZone><HostedZoneTier>ADVANCED</HostedZoneTier></Config><ResourceRecordSetCount>7</ResourceRecordSetCount><Features><ChangeHistory><Status>ENABLED</Status></ChangeHistory></Features></HostedZone>"#;

fn zone() -> String {
    format!(
        r#"<?xml version="1.0"?><GetHostedZoneResponse {NS}>{ZONE}<DelegationSet><Id>/delegationset/N1</Id><NameServers><NameServer>ns-1.awsdns-01.com</NameServer><NameServer>ns-2.awsdns-02.org</NameServer></NameServers></DelegationSet><VPCs><VPC><VPCRegion>us-east-2</VPCRegion><VPCId>vpc-1</VPCId></VPC></VPCs></GetHostedZoneResponse>"#
    )
}

/// Two pages of records: the second starts at `www`, weighted `blue`.
fn records(query: &str) -> String {
    let (sets, more) = if query.contains("name=www.web.example.") {
        (
            r#"<ResourceRecordSet><Name>www.web.example.</Name><Type>A</Type><SetIdentifier>blue</SetIdentifier><Weight>10</Weight><TTL>60</TTL><ResourceRecords><ResourceRecord><Value>192.0.2.10</Value></ResourceRecord></ResourceRecords><HealthCheckId>hc-1</HealthCheckId></ResourceRecordSet>
<ResourceRecordSet><Name>www.web.example.</Name><Type>A</Type><SetIdentifier>east</SetIdentifier><Region>us-east-1</Region><AliasTarget><HostedZoneId>Z35SXDOTRQ7X7K</HostedZoneId><DNSName>dualstack.web-1.us-east-1.elb.amazonaws.com.</DNSName><EvaluateTargetHealth>true</EvaluateTargetHealth></AliasTarget></ResourceRecordSet>
<ResourceRecordSet><Name>\052.web.example.</Name><Type>A</Type><SetIdentifier>main</SetIdentifier><Failover>PRIMARY</Failover><TTL>60</TTL><ResourceRecords><ResourceRecord><Value>192.0.2.20</Value></ResourceRecord></ResourceRecords></ResourceRecordSet>
<ResourceRecordSet><Name>geo.web.example.</Name><Type>A</Type><SetIdentifier>ca</SetIdentifier><GeoLocation><CountryCode>US</CountryCode><SubdivisionCode>CA</SubdivisionCode></GeoLocation><TTL>60</TTL><ResourceRecords><ResourceRecord><Value>192.0.2.30</Value></ResourceRecord></ResourceRecords></ResourceRecordSet>
<ResourceRecordSet><Name>multi.web.example.</Name><Type>A</Type><SetIdentifier>m1</SetIdentifier><MultiValueAnswer>true</MultiValueAnswer><TTL>60</TTL><ResourceRecords><ResourceRecord><Value>192.0.2.40</Value></ResourceRecord></ResourceRecords></ResourceRecordSet>
<ResourceRecordSet><Name>ip.web.example.</Name><Type>A</Type><SetIdentifier>office</SetIdentifier><CidrRoutingConfig><CollectionId>c-1</CollectionId><LocationName>office</LocationName></CidrRoutingConfig><TTL>60</TTL><ResourceRecords><ResourceRecord><Value>192.0.2.50</Value></ResourceRecord></ResourceRecords></ResourceRecordSet>
<ResourceRecordSet><Name>near.web.example.</Name><Type>A</Type><SetIdentifier>near</SetIdentifier><GeoProximityLocation><Coordinates><Latitude>49.22</Latitude><Longitude>-74.01</Longitude></Coordinates></GeoProximityLocation><TTL>60</TTL><ResourceRecords><ResourceRecord><Value>192.0.2.60</Value></ResourceRecord></ResourceRecords></ResourceRecordSet>"#,
            "<IsTruncated>false</IsTruncated>",
        )
    } else {
        (
            r#"<ResourceRecordSet><Name>web.example.</Name><Type>NS</Type><TTL>172800</TTL><ResourceRecords><ResourceRecord><Value>ns-1.awsdns-01.com.</Value></ResourceRecord><ResourceRecord><Value>ns-2.awsdns-02.org.</Value></ResourceRecord></ResourceRecords></ResourceRecordSet>"#,
            "<IsTruncated>true</IsTruncated><NextRecordName>www.web.example.</NextRecordName><NextRecordType>A</NextRecordType><NextRecordIdentifier>blue</NextRecordIdentifier>",
        )
    };
    format!(
        r#"<?xml version="1.0"?><ListResourceRecordSetsResponse {NS}><ResourceRecordSets>{sets}</ResourceRecordSets>{more}<MaxItems>300</MaxItems></ListResourceRecordSetsResponse>"#
    )
}

fn tags() -> String {
    format!(
        r#"<?xml version="1.0"?><ListTagsForResourceResponse {NS}><ResourceTagSet><ResourceType>hostedzone</ResourceType><ResourceId>Z1</ResourceId><Tags><Tag><Key>team</Key><Value>web</Value></Tag></Tags></ResourceTagSet></ListTagsForResourceResponse>"#
    )
}

/// Which call a request is, from its path.
fn operation(path: &str) -> &'static str {
    match path.trim_start_matches("/2013-04-01/") {
        "hostedzone" => "ListHostedZones",
        "queryloggingconfig" => "ListQueryLoggingConfigs",
        p if p.ends_with("/dnssec") => "GetDNSSEC",
        p if p.starts_with("tags/") => "ListTagsForResource",
        p if p.ends_with("/rrset") => "ListResourceRecordSets",
        p if p.starts_with("hostedzone/") => "GetHostedZone",
        _ => "",
    }
}

type Respond = fn(&str, &str) -> (u16, String);

/// A client in us-east-2 that answers each Route 53 request with
/// `respond(operation, query)`; it records the method, host, path and query
/// of each.
fn client(respond: Respond) -> (Route53Client, Arc<Mutex<Vec<String>>>) {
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
        let (status, answer) = respond(operation(uri.path()), &query);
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
    let client = Route53Client::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-2",
        "123456789012",
    ));
    (client, seen)
}

fn answer(operation: &str, query: &str) -> (u16, String) {
    match operation {
        "ListHostedZones" => (200, zones(query)),
        "GetHostedZone" => (200, zone()),
        "ListResourceRecordSets" => (200, records(query)),
        "ListTagsForResource" => (200, tags()),
        "GetDNSSEC" => (
            200,
            format!(
                r#"<?xml version="1.0"?><GetDNSSECResponse {NS}><Status><ServeSignature>SIGNING</ServeSignature></Status><KeySigningKeys/></GetDNSSECResponse>"#
            ),
        ),
        "ListQueryLoggingConfigs" => (
            200,
            format!(
                r#"<?xml version="1.0"?><ListQueryLoggingConfigsResponse {NS}><QueryLoggingConfigs><QueryLoggingConfig><Id>q1</Id><HostedZoneId>Z1</HostedZoneId><CloudWatchLogsLogGroupArn>arn:aws:logs:us-east-1:123456789012:log-group:/aws/route53/web</CloudWatchLogsLogGroupArn></QueryLoggingConfig></QueryLoggingConfigs></ListQueryLoggingConfigsResponse>"#
            ),
        ),
        _ => (400, denied("Unexpected")),
    }
}

#[tokio::test]
async fn every_page_of_zones_reads_from_the_global_endpoint() {
    let (route53, seen) = client(answer);
    let zones = route53.list_hosted_zones().await.unwrap();
    let ids: Vec<_> = zones.iter().map(|z| z.id.as_str()).collect();
    assert_eq!(ids, ["Z2", "Z3", "Z1"], "by name: {zones:?}");
    assert_eq!(
        zones[2],
        HostedZone {
            id: "Z1".into(),
            arn: "arn:aws:route53:::hostedzone/Z1".into(),
            name: "web.example.".into(),
            private: false,
            comment: "Web team".into(),
            record_count: Some(7),
            tier: "ADVANCED".into(),
            linked_service: String::new(),
            change_history: "ENABLED".into(),
            public_dns_fallback: String::new(),
            caller_reference: "r1".into(),
        }
    );
    let private = &zones[1];
    assert!(private.private);
    assert_eq!(private.linked_service, "servicediscovery.amazonaws.com");
    assert_eq!(private.public_dns_fallback, "DISABLED");
    // What the API left out stays unread.
    let plain = &zones[0];
    assert_eq!(
        (plain.comment.as_str(), plain.change_history.as_str()),
        ("", "")
    );

    // Only reads, both pages, at the global endpoint from us-east-2.
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(
        seen.iter()
            .all(|r| r.starts_with("GET route53.amazonaws.com /2013-04-01/hostedzone?")),
        "{seen:?}"
    );
    assert!(seen[1].contains("marker=Z2"), "{seen:?}");
}

/// The page of the zone `id`, then the own read of each of its tabs.
async fn with_tabs(route53: &Route53Client, id: &str) -> HostedZoneDetail {
    let mut detail = route53.hosted_zone_details(id).await.unwrap();
    detail.records = Some(route53.records(id).await);
    detail.tags = Some(route53.tags(id).await);
    detail
}

#[tokio::test]
async fn a_zone_page_reads_the_zone_and_each_tab_every_record_page_and_its_tags() {
    let (route53, seen) = client(answer);
    let detail = route53.hosted_zone_details("Z1").await.unwrap();
    assert_eq!((&detail.records, &detail.tags), (&None, &None));
    assert!(
        !seen.lock().unwrap().iter().any(|c| {
            let path = c.split(' ').nth(2).unwrap_or_default();
            let path = path.split('?').next().unwrap_or_default();
            ["ListResourceRecordSets", "ListTagsForResource"].contains(&operation(path))
        }),
        "no tab is read with the page"
    );
    let detail = with_tabs(&route53, "Z1").await;
    assert_eq!(detail.zone.name, "web.example.");
    assert_eq!(detail.zone.tier, "ADVANCED");
    assert_eq!(
        detail.name_servers,
        ["ns-1.awsdns-01.com", "ns-2.awsdns-02.org"]
    );
    assert_eq!(detail.tags, Some(Ok(vec![("team".into(), "web".into())])));
    assert_eq!(detail.delegation_set_id, "N1");
    assert_eq!(detail.vpcs, ["vpc-1 (us-east-2)"]);
    assert_eq!(detail.dnssec, Ok("SIGNING".into()));
    assert_eq!(
        detail.query_logs,
        Ok(vec![
            "arn:aws:logs:us-east-1:123456789012:log-group:/aws/route53/web".into()
        ])
    );

    let records = detail.records.unwrap().unwrap();
    assert_eq!(records.len(), 8, "both pages: {records:?}");
    assert_eq!(
        records[0],
        Record {
            name: "web.example.".into(),
            kind: "NS".into(),
            routing: Routing::Simple,
            values: vec!["ns-1.awsdns-01.com.".into(), "ns-2.awsdns-02.org.".into()],
            alias: None,
            ttl: Some(172800),
            health_check: String::new(),
            id: String::new(),
        }
    );
    assert_eq!(
        (&records[1].routing, records[1].health_check.as_str()),
        (&Routing::Weighted(10), "hc-1")
    );
    assert_eq!(records[1].id, "blue");
    let alias = &records[2];
    assert_eq!(alias.routing, Routing::Latency("us-east-1".into()));
    assert_eq!(
        alias.alias,
        Some(Alias {
            dns_name: "dualstack.web-1.us-east-1.elb.amazonaws.com.".into(),
            evaluate_target_health: true,
        })
    );
    assert_eq!((alias.ttl, alias.values.len()), (None, 0));
    assert_eq!(
        records[3].name, r"\052.web.example.",
        "as the API escapes it"
    );
    assert_eq!(records[3].routing, Routing::Failover("PRIMARY".into()));
    assert_eq!(
        records[4].routing,
        Routing::Geolocation {
            continent: String::new(),
            country: "US".into(),
            subdivision: "CA".into(),
        }
    );
    assert_eq!(records[5].routing, Routing::MultivalueAnswer);
    assert_eq!(records[6].routing, Routing::IpBased("office".into()));
    assert_eq!(
        records[7].routing,
        Routing::Geoproximity("49.22, -74.01".into())
    );

    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().all(|r| r.starts_with("GET ")), "{seen:?}");
    let pages: Vec<_> = seen.iter().filter(|r| r.contains("/rrset?")).collect();
    assert_eq!(pages.len(), 2, "{seen:?}");
    assert!(
        pages[1].contains("name=www.web.example.")
            && pages[1].contains("type=A")
            && pages[1].contains("identifier=blue"),
        "the second page starts where the first stopped: {pages:?}"
    );
    assert!(
        seen.iter()
            .any(|r| r.contains(" /2013-04-01/tags/hostedzone/Z1?")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_failed_tab_read_leaves_the_other_and_a_failed_zone_read_fails_the_page() {
    let (route53, _) = client(|operation, query| match operation {
        "ListResourceRecordSets" => (403, denied("ListResourceRecordSets")),
        _ => answer(operation, query),
    });
    let detail = with_tabs(&route53, "Z1").await;
    let error = detail.records.unwrap().unwrap_err();
    assert!(
        error.contains("Route 53 ListResourceRecordSets") && error.contains("AccessDenied"),
        "{error}"
    );
    assert_eq!(detail.tags.unwrap().unwrap().len(), 1);
    assert_eq!(detail.zone.id, "Z1");

    let (route53, _) = client(|operation, query| match operation {
        "GetHostedZone" => (403, denied("GetHostedZone")),
        _ => answer(operation, query),
    });
    let error = format!("{:#}", route53.hosted_zone_details("Z1").await.unwrap_err());
    assert!(error.contains("route53:GetHostedZone"), "{error}");

    let (route53, _) = client(|operation, query| match operation {
        "ListHostedZones" => (403, denied("ListHostedZones")),
        _ => answer(operation, query),
    });
    let error = format!("{:#}", route53.list_hosted_zones().await.unwrap_err());
    assert!(error.contains("route53:ListHostedZones"), "{error}");
}

#[tokio::test]
async fn a_record_page_that_points_back_ends_the_read() {
    let (route53, seen) = client(|operation, query| match operation {
        "ListResourceRecordSets" => (
            200,
            format!(
                r#"<?xml version="1.0"?><ListResourceRecordSetsResponse {NS}><ResourceRecordSets></ResourceRecordSets><IsTruncated>true</IsTruncated><NextRecordName>a.web.example.</NextRecordName><NextRecordType>A</NextRecordType><MaxItems>300</MaxItems></ListResourceRecordSetsResponse>"#
            ),
        ),
        _ => answer(operation, query),
    });
    let detail = with_tabs(&route53, "Z1").await;
    let error = detail.records.unwrap().unwrap_err();
    assert!(error.contains("starts where this one did"), "{error}");
    let pages = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.contains("/rrset?"))
        .count();
    assert_eq!(pages, 2, "no third read of the same page");
}
