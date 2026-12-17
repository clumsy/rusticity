use crate::ami::{AmiClient, Permission};
use crate::config::AwsConfig;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const NS: &str = r#"xmlns="http://ec2.amazonaws.com/doc/2016-11-15/""#;
const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>You are not authorized to perform this operation.</Message></Error></Errors><RequestID>1</RequestID></Response>";

/// `ami-0web`, named `web` by its tag, on the first page; `ami-0old`, with
/// no tags and no mappings, on the second.
fn images(body: &str) -> String {
    let web = "<item><imageId>ami-0web</imageId><imageLocation>123456789012/web-image</imageLocation>\
<imageState>available</imageState><imageOwnerId>123456789012</imageOwnerId><creationDate>2023-11-14T22:13:20.000Z</creationDate>\
<isPublic>false</isPublic><architecture>x86_64</architecture><imageType>machine</imageType><platformDetails>Linux/UNIX</platformDetails>\
<usageOperation>RunInstances</usageOperation><rootDeviceType>ebs</rootDeviceType><rootDeviceName>/dev/xvda</rootDeviceName>\
<blockDeviceMapping><item><deviceName>/dev/xvda</deviceName><ebs><snapshotId>snap-0root</snapshotId><volumeSize>8</volumeSize>\
<volumeType>gp3</volumeType><iops>3000</iops><throughput>125</throughput><encrypted>true</encrypted>\
<kmsKeyId>arn:aws:kms:us-east-2:123456789012:key/k1</kmsKeyId><deleteOnTermination>true</deleteOnTermination></ebs></item>\
<item><deviceName>/dev/sdb</deviceName><virtualName>ephemeral0</virtualName></item></blockDeviceMapping>\
<virtualizationType>hvm</virtualizationType><hypervisor>xen</hypervisor><name>web-2023</name><description>web</description>\
<bootMode>uefi</bootMode><deprecationTime>2030-01-01T00:00:00.000Z</deprecationTime><enaSupport>true</enaSupport>\
<tagSet><item><key>team</key><value>web</value></item><item><key>Name</key><value>web</value></item></tagSet></item>";
    let old = "<item><imageId>ami-0old</imageId><imageState>deregistered</imageState><name>old</name></item>";
    if body.contains("NextToken=i2") {
        format!(
            "<DescribeImagesResponse {NS}><imagesSet>{old}</imagesSet></DescribeImagesResponse>"
        )
    } else if body.contains("ImageId.1=ami-0web") {
        format!(
            "<DescribeImagesResponse {NS}><imagesSet>{web}</imagesSet></DescribeImagesResponse>"
        )
    } else {
        format!("<DescribeImagesResponse {NS}><imagesSet>{web}</imagesSet><nextToken>i2</nextToken></DescribeImagesResponse>")
    }
}

const PERMISSIONS: &str = "<DescribeImageAttributeResponse xmlns=\"http://ec2.amazonaws.com/doc/2016-11-15/\"><imageId>ami-0web</imageId>\
<launchPermission><item><userId>210987654321</userId></item><item><group>all</group></item>\
<item><organizationArn>arn:aws:organizations::1:organization/o-1</organization></item></launchPermission></DescribeImageAttributeResponse>";

fn action(body: &str) -> &str {
    body.split('&')
        .find_map(|p| p.strip_prefix("Action="))
        .unwrap_or_default()
}

fn client(respond: fn(&str) -> (u16, String)) -> (AmiClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(body.clone());
        let (status, answer) = respond(&body);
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "123456789012");
    (AmiClient::new(config), seen)
}

fn answer(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeImages" => (200, images(body)),
        "DescribeImageAttribute" => (
            200,
            PERMISSIONS.replace("</organization>", "</organizationArn>"),
        ),
        _ => (403, DENIED.into()),
    }
}

fn permissions_denied(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeImages" => (200, images(body)),
        _ => (403, DENIED.into()),
    }
}

#[tokio::test]
async fn the_list_reads_every_page_of_the_images_the_account_owns() {
    let (client, seen) = client(answer);
    let images = Box::pin(client.list_images()).await.unwrap();
    let ids: Vec<&str> = images.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["ami-0old", "ami-0web"], "by name, the unnamed first");
    let web = &images[1];
    assert_eq!(web.name, "web");
    assert_eq!(web.image_name, "web-2023");
    assert_eq!(web.arn, "arn:aws:ec2:us-east-2::image/ami-0web");
    assert_eq!(web.created, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(web.deprecation, "2030-01-01 00:00:00 (UTC)");
    assert_eq!(web.public, Some(false));
    assert_eq!(web.platform_details, "Linux/UNIX");
    assert_eq!(web.tags[0], ("Name".into(), "web".into()));
    assert_eq!(web.devices.len(), 2);
    let root = &web.devices[0];
    assert_eq!(root.snapshot, "snap-0root");
    assert_eq!(
        (root.size, root.iops, root.throughput, root.encrypted),
        (Some(8), Some(3000), Some(125), Some(true))
    );
    assert_eq!(root.volume_type, "gp3");
    assert_eq!(web.devices[1].virtual_name, "ephemeral0");
    let bodies = seen.lock().unwrap();
    assert_eq!(bodies.len(), 2);
    assert!(bodies[0].contains("Owner.1=self"), "{}", bodies[0]);
}

#[tokio::test]
async fn the_page_reads_the_image_and_its_tab_who_may_launch_it() {
    let (client, _) = client(answer);
    let detail = Box::pin(client.image_details("ami-0web")).await.unwrap();
    assert_eq!(detail.image.id, "ami-0web");
    assert_eq!(detail.permissions, None, "read by its tab");
    let rows = client.permissions("ami-0web").await.unwrap();
    let kinds: Vec<(&str, &str)> = rows
        .iter()
        .map(|p: &Permission| (p.kind.as_str(), p.value.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("Account ID", "210987654321"),
            ("Group", "all"),
            (
                "Organization ARN",
                "arn:aws:organizations::1:organization/o-1"
            ),
        ]
    );
}

#[tokio::test]
async fn a_failed_permissions_read_leaves_the_image_and_says_why() {
    let (client, _) = client(permissions_denied);
    let detail = Box::pin(client.image_details("ami-0web")).await.unwrap();
    assert_eq!(detail.image.id, "ami-0web");
    let error = client.permissions("ami-0web").await.unwrap_err();
    assert!(error.contains("EC2 DescribeImageAttribute"), "{error}");
}

#[tokio::test]
async fn an_image_that_is_not_returned_is_not_found() {
    fn none(_: &str) -> (u16, String) {
        (
            200,
            format!("<DescribeImagesResponse {NS}><imagesSet/></DescribeImagesResponse>"),
        )
    }
    let (client, _) = client(none);
    let error = client.image("ami-0gone").await.unwrap_err().to_string();
    assert!(error.contains("ami-0gone"), "{error}");
}
