//! Related resources of a load balancer: its VPC, subnets and security
//! groups, every certificate of its listeners and its target groups.
use super::*;

const LB: &str =
    "arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/web/50dc6c495c0c9188";
const HTTPS: &str =
    "arn:aws:elasticloadbalancing:us-east-1:123456789012:listener/app/web/50dc6c495c0c9188/https";
const DEFAULT_CERT: &str = "arn:aws:acm:us-east-1:123456789012:certificate/default";
const SNI_CERT: &str = "arn:aws:acm:us-east-1:123456789012:certificate/sni";
const IAM_CERT: &str = "arn:aws:iam::123456789012:server-certificate/legacy";
const TG: &str =
    "arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/web-tg/73e2d6bc24d8a067";
const NS: &str = r#"xmlns="http://elasticloadbalancing.amazonaws.com/doc/2015-12-01/""#;

fn answer(action: &str, body: &str) -> (u16, String) {
    let xml = |action: &str, result: &str| {
        format!(
            r#"<{action}Response {NS}><{action}Result>{result}</{action}Result><ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></{action}Response>"#
        )
    };
    match action {
        "DescribeLoadBalancers" => (200, xml(action, &format!(
            "<LoadBalancers><member><LoadBalancerArn>{LB}</LoadBalancerArn><LoadBalancerName>web</LoadBalancerName><VpcId>vpc-0web</VpcId>\
             <AvailabilityZones><member><ZoneName>us-east-1a</ZoneName><SubnetId>subnet-0a</SubnetId></member>\
             <member><ZoneName>us-east-1b</ZoneName><SubnetId>subnet-0b</SubnetId></member></AvailabilityZones>\
             <SecurityGroups><member>sg-0web</member></SecurityGroups><Type>application</Type></member></LoadBalancers>"
        ))),
        // An HTTPS listener with a default certificate, and HTTP with none.
        "DescribeListeners" => (200, xml(action, &format!(
            "<Listeners><member><ListenerArn>{HTTPS}</ListenerArn><LoadBalancerArn>{LB}</LoadBalancerArn><Port>443</Port><Protocol>HTTPS</Protocol>\
             <Certificates><member><CertificateArn>{DEFAULT_CERT}</CertificateArn></member></Certificates></member>\
             <member><ListenerArn>{LB}/http</ListenerArn><LoadBalancerArn>{LB}</LoadBalancerArn><Port>80</Port><Protocol>HTTP</Protocol></member></Listeners>"
        ))),
        // Every certificate of the HTTPS listener: its default, an SNI one
        // and an IAM server certificate, over two pages.
        "DescribeListenerCertificates" if body.contains("Marker=page2") => (200, xml(action, &format!(
            "<Certificates><member><CertificateArn>{IAM_CERT}</CertificateArn><IsDefault>false</IsDefault></member></Certificates>"
        ))),
        "DescribeListenerCertificates" => (200, xml(action, &format!(
            "<Certificates><member><CertificateArn>{DEFAULT_CERT}</CertificateArn><IsDefault>true</IsDefault></member>\
             <member><CertificateArn>{SNI_CERT}</CertificateArn><IsDefault>false</IsDefault></member></Certificates><NextMarker>page2</NextMarker>"
        ))),
        "DescribeTargetGroups" => (200, xml(action, &format!(
            "<TargetGroups><member><TargetGroupArn>{TG}</TargetGroupArn><TargetGroupName>web-tg</TargetGroupName></member></TargetGroups>"
        ))),
        _ => (400, format!(
            r#"<ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>User is not authorized to perform: elasticloadbalancing:{action}</Message></Error><RequestId>1</RequestId></ErrorResponse>"#
        )),
    }
}

/// Discover what the load balancer uses, `respond` answering each call;
/// every call, in order.
async fn discover_with(
    respond: fn(&str, &str) -> (u16, String),
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        let action = body
            .split('&')
            .find_map(|pair| pair.strip_prefix("Action="))
            .unwrap_or_default()
            .to_string();
        seen.lock().unwrap().push(body.clone());
        let (status, answer) = respond(&action, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(LB).unwrap();
    assert_eq!(source.kind, ResourceKind::LoadBalancer);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

#[test]
fn load_balancers_have_related_resources() {
    assert!(supported(ResourceKind::LoadBalancer));
}

#[tokio::test]
async fn a_load_balancer_names_its_network_certificates_and_target_groups() {
    let (resources, warnings, calls) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.id.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Vpc, "vpc-0web"),
            (ResourceKind::Subnet, "subnet-0a"),
            (ResourceKind::Subnet, "subnet-0b"),
            (ResourceKind::SecurityGroup, "sg-0web"),
            (ResourceKind::Certificate, "default"),
            (ResourceKind::Certificate, "sni"),
            // No view for these: they show as references.
            (ResourceKind::Reference, "server-certificate/legacy"),
            (
                ResourceKind::Reference,
                "targetgroup/web-tg/73e2d6bc24d8a067"
            ),
        ],
        "each once, in that order"
    );
    let actions: Vec<&str> = calls
        .iter()
        .map(|c| {
            c.split('&')
                .find_map(|p| p.strip_prefix("Action="))
                .unwrap()
        })
        .collect();
    assert_eq!(
        actions,
        [
            "DescribeLoadBalancers",
            "DescribeListeners",
            "DescribeListenerCertificates",
            "DescribeListenerCertificates",
            "DescribeTargetGroups",
        ],
        "only the listener with a certificate is asked for its list"
    );
    assert!(calls[2].contains("ListenerArn="), "{calls:?}");
}

#[tokio::test]
async fn a_denied_read_says_which_call_failed() {
    let (resources, warnings, _) = discover_with(|action, body| match action {
        "DescribeListeners" => (400, format!(
            r#"<ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>User is not authorized to perform: elasticloadbalancing:DescribeListeners</Message></Error><RequestId>1</RequestId></ErrorResponse>"#
        )),
        _ => answer(action, body),
    })
    .await;
    assert_eq!(resources.len(), 4, "what was read before still shows");
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("DescribeListeners") && w.contains("not authorized")),
        "{warnings:?}"
    );
}
