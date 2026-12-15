use crate::config::AwsConfig;
use crate::FsxClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

/// A client in us-east-1 answering each operation (the `x-amz-target`
/// suffix) with `respond`; it records `operation body`.
fn client(respond: fn(&str) -> (u16, String)) -> (FsxClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.rsplit('.').next())
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{operation} {body}"));
        let (status, answer) = respond(&operation);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-1", "123456789012");
    (FsxClient::new(config), seen)
}

fn answer(operation: &str) -> (u16, String) {
    let body = match operation {
        "DescribeDataRepositoryAssociations" => {
            r#"{"Associations":[{"AssociationId":"dra-1","FileSystemId":"fs-1","Lifecycle":"AVAILABLE","FileSystemPath":"/data","DataRepositoryPath":"s3://bucket/data","S3":{"AutoImportPolicy":{"Events":["NEW","CHANGED"]},"AutoExportPolicy":{"Events":["DELETED"]}}}]}"#
        }
        "DescribeStorageVirtualMachines" => {
            r#"{"StorageVirtualMachines":[{"Name":"svm-b","StorageVirtualMachineId":"svm-2","Lifecycle":"CREATED","Subtype":"DEFAULT","RootVolumeSecurityStyle":"UNIX"},{"Name":"svm-a","StorageVirtualMachineId":"svm-1","Lifecycle":"CREATED","Subtype":"DEFAULT"}]}"#
        }
        "DescribeVolumes" => {
            r#"{"Volumes":[{"Name":"data","VolumeId":"fsvol-1","Lifecycle":"CREATED","VolumeType":"ONTAP","OntapConfiguration":{"JunctionPath":"/data","SizeInMegabytes":1024}},{"Name":"zfs","VolumeId":"fsvol-2","Lifecycle":"CREATED","VolumeType":"OPENZFS","OpenZFSConfiguration":{"VolumePath":"/fsx/zfs","StorageCapacityQuotaGiB":10}}]}"#
        }
        _ => return (400, r#"{"__type":"BadRequest","Message":"denied"}"#.into()),
    };
    (200, body.into())
}

#[tokio::test]
async fn data_repository_associations_read_for_lustre_only() {
    let (fsx, seen) = client(answer);
    let rows = fsx
        .describe_data_repository_associations("fs-1", "Lustre")
        .await
        .unwrap();
    assert_eq!(
        rows,
        [[
            "dra-1",
            "s3://bucket/data",
            "/data",
            "AVAILABLE",
            "NEW, CHANGED",
            "DELETED"
        ]]
    );
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen[0].contains(r#""Name":"file-system-id""#) && seen[0].contains("fs-1"),
        "{seen:?}"
    );

    let rows = fsx
        .describe_data_repository_associations("fs-1", "Ontap")
        .await
        .unwrap();
    assert!(rows.is_empty());
    assert_eq!(seen.len(), 1, "no read for another type");
}

#[tokio::test]
async fn storage_virtual_machines_and_volumes_read_by_file_system_and_sort() {
    let (fsx, seen) = client(answer);
    let svms = fsx
        .describe_storage_virtual_machines("fs-1", "Ontap")
        .await
        .unwrap();
    assert_eq!(svms[0], ["svm-a", "svm-1", "CREATED", "DEFAULT", ""]);
    assert_eq!(svms[1][4], "UNIX");
    let volumes = fsx.describe_volumes("fs-1", "Ontap").await.unwrap();
    assert_eq!(
        volumes[0],
        ["data", "fsvol-1", "CREATED", "ONTAP", "1024 MiB", "/data"]
    );
    assert_eq!(
        volumes[1],
        ["zfs", "fsvol-2", "CREATED", "OPENZFS", "10 GiB", "/fsx/zfs"]
    );
    assert!(fsx
        .describe_storage_virtual_machines("fs-1", "Lustre")
        .await
        .unwrap()
        .is_empty());
    assert!(fsx
        .describe_volumes("fs-1", "Windows")
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        seen.lock().unwrap().len(),
        2,
        "reads only for the right types"
    );
}

#[tokio::test]
async fn a_denied_read_fails() {
    let (fsx, _) = client(|_| (400, r#"{"__type":"BadRequest","Message":"denied"}"#.into()));
    assert!(fsx.describe_volumes("fs-1", "Ontap").await.is_err());
}
