//! Related resources of an SES identity: its configuration set, where that
//! set sends events, and the hosted zone that holds its records.
use super::*;

const IDENTITY: &str = "arn:aws:ses:us-east-1:123456789012:identity/mail.example.com";
const TOPIC: &str = "arn:aws:sns:us-east-1:123456789012:bounces";
const STREAM: &str = "arn:aws:firehose:us-east-1:123456789012:deliverystream/ses-events";
const ROLE: &str = "arn:aws:iam::123456789012:role/ses-firehose";

type Respond = fn(&str) -> (u16, String);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let uri = request.uri().to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {uri}", request.method()));
        let (status, answer) = respond(&uri);
        let kind = if answer.starts_with('<') {
            "text/xml"
        } else {
            "application/json"
        };
        http::Response::builder()
            .status(status)
            .header("content-type", kind)
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(IDENTITY).unwrap();
    assert_eq!(source.kind, ResourceKind::SesIdentity);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn zones(name: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><ListHostedZonesByNameResponse xmlns="https://route53.amazonaws.com/doc/2013-04-01/"><HostedZones><HostedZone><Id>/hostedzone/Z123</Id><Name>{name}</Name><CallerReference>r</CallerReference><Config><PrivateZone>false</PrivateZone></Config><ResourceRecordSetCount>5</ResourceRecordSetCount></HostedZone></HostedZones><DNSName>{name}</DNSName><IsTruncated>false</IsTruncated><MaxItems>1</MaxItems></ListHostedZonesByNameResponse>"#
    )
}

fn answer(uri: &str) -> (u16, String) {
    if uri.contains("/v2/email/identities/mail.example.com") {
        (
            200,
            r#"{"IdentityType":"DOMAIN","VerifiedForSendingStatus":true,"FeedbackForwardingStatus":true,
"ConfigurationSetName":"default","Policies":{"send":"secret"}}"#
                .into(),
        )
    } else if uri.contains("/configuration-sets/default/event-destinations") {
        (
            200,
            format!(
                r#"{{"EventDestinations":[
 {{"Name":"sns","Enabled":true,"MatchingEventTypes":["BOUNCE"],"SnsDestination":{{"TopicArn":"{TOPIC}"}}}},
 {{"Name":"firehose","Enabled":true,"MatchingEventTypes":["SEND"],"KinesisFirehoseDestination":{{"IamRoleArn":"{ROLE}","DeliveryStreamArn":"{STREAM}"}}}},
 {{"Name":"cw","Enabled":true,"MatchingEventTypes":["SEND"],"CloudWatchDestination":{{"DimensionConfigurations":[]}}}}
]}}"#
            ),
        )
    } else if uri.contains("hostedzonesbyname") && uri.contains("dnsname=mail.example.com") {
        // No zone of its own: the next zone by name is another one.
        (200, zones("other.com."))
    } else if uri.contains("hostedzonesbyname") && uri.contains("dnsname=example.com") {
        (200, zones("example.com."))
    } else {
        (403, r#"{"message":"not authorized"}"#.into())
    }
}

#[test]
fn ses_identities_have_related_resources() {
    assert!(supported(ResourceKind::SesIdentity));
}

#[tokio::test]
async fn an_identity_names_its_configuration_set_event_destinations_and_zone() {
    let (resources, warnings, seen) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.id.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Reference, "configuration-set/default"),
            (ResourceKind::Topic, "bounces"),
            (ResourceKind::DeliveryStream, "ses-events"),
            (ResourceKind::Role, "ses-firehose"),
            (ResourceKind::HostedZone, "Z123"),
        ],
        "the zone of the domain above it"
    );
    assert!(
        !format!("{resources:?}").contains("secret"),
        "never a policy"
    );
    assert!(
        seen.iter().all(|c| c.starts_with("GET")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn unreadable_destinations_warn_and_keep_the_rest() {
    let (resources, warnings, _) = discover_with(|uri| {
        if uri.contains("event-destinations") {
            (403, r#"{"message":"not authorized"}"#.into())
        } else {
            answer(uri)
        }
    })
    .await;
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("GetConfigurationSetEventDestinations")),
        "{warnings:?}"
    );
    let kinds: Vec<ResourceKind> = resources.iter().map(|r| r.kind).collect();
    assert_eq!(kinds, [ResourceKind::Reference, ResourceKind::HostedZone]);
}
