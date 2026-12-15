use crate::config::AwsConfig;
use crate::ses::DnsRecord;
use crate::SesClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const EXAMPLE: &str = "arn:aws:ses:us-east-2:123456789012:identity/example.com";

fn identities(body: &str) -> String {
    if body.contains(r#""NextToken":"t2""#) {
        r#"{"EmailIdentities":[{"IdentityType":"DOMAIN","IdentityName":"example.com","SendingEnabled":true,"VerificationStatus":"SUCCESS"}]}"#.into()
    } else {
        r#"{"EmailIdentities":[{"IdentityType":"EMAIL_ADDRESS","IdentityName":"ops@example.org","SendingEnabled":false,"VerificationStatus":"PENDING"}],"NextToken":"t2"}"#.into()
    }
}

fn domain() -> String {
    r#"{"IdentityType":"DOMAIN","FeedbackForwardingStatus":true,"VerifiedForSendingStatus":true,
"DkimAttributes":{"SigningEnabled":true,"Status":"SUCCESS","Tokens":["tok1","tok2"],
 "SigningAttributesOrigin":"AWS_SES","CurrentSigningKeyLength":"RSA_2048_BIT","NextSigningKeyLength":"RSA_1024_BIT","LastKeyGenerationTimestamp":1700000000},
"MailFromAttributes":{"MailFromDomain":"mail.example.com","MailFromDomainStatus":"SUCCESS","BehaviorOnMxFailure":"USE_DEFAULT_VALUE"},
"Policies":{"send":"{\"Statement\":\"secret\"}"},
"Tags":[{"Key":"team","Value":"mail"},{"Key":"app","Value":"shop"}],
"ConfigurationSetName":"default","VerificationStatus":"SUCCESS"}"#
        .into()
}

fn denied() -> (u16, String) {
    (
        403,
        r#"{"message":"User is not authorized to perform: ses:ListEmailIdentities"}"#.into(),
    )
}

/// The operation is the method and path; `body` is the request body.
fn answer(method: &str, path: &str, body: &str) -> (u16, String) {
    match (method, path) {
        ("POST", "/v2/email/list-identities") => (200, identities(body)),
        ("GET", "/v2/email/identities/example.com") => (200, domain()),
        _ => denied(),
    }
}

type Respond = fn(&str, &str, &str) -> (u16, String);

/// A client in us-east-2 of account 123456789012 that answers each
/// method, path and body with `respond`; it records each call as `method
/// path body`.
fn client(respond: Respond) -> (SesClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().to_string();
        let path = uri.split("amazonaws.com").nth(1).unwrap_or_default();
        let path = path.split('?').next().unwrap_or_default().to_string();
        let method = request.method().to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{method} {path} {body}"));
        let (status, answer) = respond(&method, &path, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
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
    (SesClient::new(config), seen)
}

#[tokio::test]
async fn identities_are_every_page_by_name() {
    let (ses, seen) = client(answer);
    let identities = ses.list_identities().await.unwrap();
    let names: Vec<&str> = identities.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["example.com", "ops@example.org"]);
    let (domain, address) = (&identities[0], &identities[1]);
    assert_eq!(domain.arn, EXAMPLE);
    assert_eq!(
        (domain.kind.as_str(), domain.status.as_str(), domain.sending),
        ("DOMAIN", "SUCCESS", true)
    );
    assert_eq!(
        (
            address.kind.as_str(),
            address.status.as_str(),
            address.sending
        ),
        ("EMAIL_ADDRESS", "PENDING", false)
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
}

#[tokio::test]
async fn a_domain_page_reads_its_dkim_records_mail_from_and_tags() {
    let (ses, seen) = client(answer);
    let detail = ses.identity_details("example.com").await.unwrap();
    assert_eq!(detail.identity.arn, EXAMPLE);
    assert_eq!(detail.identity.status, "SUCCESS");
    assert!(detail.identity.sending);
    assert!(detail.feedback_forwarding);
    assert!(detail.dkim_signing);
    assert_eq!(detail.dkim_status, "SUCCESS");
    assert_eq!(detail.dkim_origin, "AWS_SES");
    assert_eq!(detail.dkim_key_length, "RSA_2048_BIT");
    assert_eq!(detail.mail_from, "mail.example.com");
    assert_eq!(detail.mail_from_status, "SUCCESS");
    assert_eq!(detail.mail_from_failure, "USE_DEFAULT_VALUE");
    assert_eq!(detail.configuration_set, "default");
    assert_eq!(
        detail.dkim_records[0],
        DnsRecord {
            name: "tok1._domainkey.example.com".into(),
            kind: "CNAME".into(),
            value: "tok1.dkim.amazonses.com".into(),
        }
    );
    assert_eq!(detail.region, "us-east-2");
    assert_eq!(detail.dkim_next_key_length, "RSA_1024_BIT");
    assert_eq!(detail.dkim_last_generated, "2023-11-14 22:13:20 (UTC)");
    // Two DKIM CNAMEs, then the MAIL FROM MX and TXT.
    assert_eq!(detail.dkim_records.len(), 4);
    assert_eq!(
        detail.dkim_records[2],
        DnsRecord {
            name: "mail.example.com".into(),
            kind: "MX".into(),
            value: "10 feedback-smtp.us-east-2.amazonses.com".into(),
        }
    );
    assert_eq!(detail.dkim_records[3].kind, "TXT");
    let tags = vec![
        ("app".into(), "shop".into()),
        ("team".into(), "mail".into()),
    ];
    assert_eq!(detail.tags, tags);
    assert!(!format!("{detail:?}").contains("secret"), "never a policy");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "one read: {seen:?}");
}

#[tokio::test]
async fn a_denied_read_fails_and_a_missing_identity_is_not_found() {
    let (ses, _) = client(|_, _, _| denied());
    let error = ses.list_identities().await.unwrap_err().to_string();
    assert!(
        error.starts_with("SES ListEmailIdentities") && error.contains("not authorized"),
        "{error}"
    );
    let error = ses
        .identity_details("example.com")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("SES GetEmailIdentity"), "{error}");

    let (ses, _) = client(|_, _, _| (200, "{}".into()));
    let error = ses
        .identity_details("gone.com")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not found or not accessible: gone.com"),
        "{error}"
    );
}
