//! Related resources of a volume: its KMS key and the instances it is
//! attached to.
use super::*;

const VOLUME: &str = "arn:aws:ec2:us-east-1:123456789012:volume/vol-0data";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

async fn discover_with(
    respond: fn(&str) -> (u16, String),
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        seen.lock().unwrap().push(body.clone());
        let (status, answer) = respond(&body);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(VOLUME).unwrap();
    assert_eq!(source.kind, ResourceKind::Volume);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

fn volume(_: &str) -> (u16, String) {
    (
        200,
        format!(
            r#"<DescribeVolumesResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/"><volumeSet><item>
<volumeId>vol-0data</volumeId><status>in-use</status><encrypted>true</encrypted><kmsKeyId>{KEY}</kmsKeyId>
<attachmentSet><item><volumeId>vol-0data</volumeId><instanceId>i-0web</instanceId><device>/dev/xvdf</device><status>attached</status></item>
<item><volumeId>vol-0data</volumeId><instanceId>i-0api</instanceId><device>/dev/xvdg</device><status>attached</status></item></attachmentSet>
</item></volumeSet></DescribeVolumesResponse>"#
        ),
    )
}

#[test]
fn volumes_have_related_resources() {
    assert!(supported(ResourceKind::Volume));
}

#[tokio::test]
async fn a_volume_names_its_key_and_each_instance_it_is_attached_to() {
    let (resources, warnings, calls) = discover_with(volume).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.id.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Instance, "i-0web"),
            (ResourceKind::Instance, "i-0api"),
        ]
    );
    assert_eq!(
        calls.len(),
        1,
        "one DescribeVolumes, never its status: {calls:?}"
    );
    assert!(calls[0].contains("VolumeId.1=vol-0data"), "{calls:?}");
}

#[tokio::test]
async fn a_volume_that_is_gone_warns() {
    let (resources, warnings, _) = discover_with(|_| {
        (
            200,
            r#"<DescribeVolumesResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/"><volumeSet/></DescribeVolumesResponse>"#.into(),
        )
    })
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("not found")),
        "{warnings:?}"
    );
}
