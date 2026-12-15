//! Related resources of an AMI (its snapshots and their keys) and of a
//! snapshot (its volume, its key and the AMIs built from it).
use super::*;

const IMAGE: &str = "arn:aws:ec2:us-east-1::image/ami-0web";
const SNAPSHOT: &str = "arn:aws:ec2:us-east-1::snapshot/snap-0root";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const NS: &str = r#"xmlns="http://ec2.amazonaws.com/doc/2016-11-15/""#;

async fn discover_with(
    arn: &str,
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
    let source = Resource::from_arn(arn).unwrap();
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

fn images(_: &str) -> String {
    format!(
        r#"<DescribeImagesResponse {NS}><imagesSet><item><imageId>ami-0web</imageId>
<blockDeviceMapping><item><deviceName>/dev/xvda</deviceName><ebs><snapshotId>snap-0root</snapshotId><kmsKeyId>{KEY}</kmsKeyId></ebs></item>
<item><deviceName>/dev/xvdb</deviceName><ebs><snapshotId>snap-0data</snapshotId><kmsKeyId>{KEY}</kmsKeyId></ebs></item>
<item><deviceName>/dev/sdc</deviceName><virtualName>ephemeral0</virtualName></item></blockDeviceMapping>
</item></imagesSet></DescribeImagesResponse>"#
    )
}

fn answer(body: &str) -> (u16, String) {
    if body.contains("Action=DescribeImages") {
        (200, images(body))
    } else if body.contains("Action=DescribeSnapshots") {
        (
            200,
            format!(
                r#"<DescribeSnapshotsResponse {NS}><snapshotSet><item><snapshotId>snap-0root</snapshotId>
<volumeId>vol-0data</volumeId><kmsKeyId>{KEY}</kmsKeyId></item></snapshotSet></DescribeSnapshotsResponse>"#
            ),
        )
    } else {
        (500, "<Response/>".into())
    }
}

#[test]
fn images_and_snapshots_have_related_resources() {
    assert!(supported(ResourceKind::Image));
    assert!(supported(ResourceKind::Snapshot));
}

#[tokio::test]
async fn an_image_names_its_snapshots_and_each_key_once() {
    let (resources, warnings, calls) = discover_with(IMAGE, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.id.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Snapshot, "snap-0root"),
            (ResourceKind::Snapshot, "snap-0data"),
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
        ]
    );
    assert_eq!(
        resources[0].arn,
        "arn:aws:ec2:us-east-1::snapshot/snap-0root"
    );
    assert_eq!(calls.len(), 1, "one DescribeImages: {calls:?}");
    assert!(calls[0].contains("ImageId.1=ami-0web"), "{calls:?}");
}

#[tokio::test]
async fn a_snapshot_names_its_volume_its_key_and_the_images_built_from_it() {
    let (resources, warnings, calls) = discover_with(SNAPSHOT, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.id.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Volume, "vol-0data"),
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Image, "ami-0web"),
        ]
    );
    assert_eq!(calls.len(), 2, "the snapshot, then the AMIs: {calls:?}");
    assert!(calls[1].contains("Owner.1=self"), "{calls:?}");
}

#[tokio::test]
async fn a_failed_images_read_warns_and_keeps_the_volume_and_key() {
    let (resources, warnings, _) = discover_with(SNAPSHOT, |body| {
        if body.contains("Action=DescribeImages") {
            (
                403,
                "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>no</Message></Error></Errors></Response>".into(),
            )
        } else {
            answer(body)
        }
    })
    .await;
    assert_eq!(resources.len(), 2);
    assert!(
        warnings.iter().any(|w| w.contains("DescribeImages")),
        "{warnings:?}"
    );
}
