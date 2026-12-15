//! The Metadata tab of one bucket: its S3 Metadata configuration.
use super::{part, Part};
use aws_sdk_s3::Client;

/// One metadata table of the configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetadataTable {
    /// `Journal` or `Live inventory`.
    pub kind: String,
    /// The table state: `ACTIVE`, `CREATING`, `FAILED`, ...
    pub status: String,
    pub name: String,
    pub arn: String,
    /// The days journal records are kept; `None` when they do not expire.
    pub expires_after_days: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    /// The table bucket the tables are in.
    pub table_bucket: String,
    pub tables: Vec<MetadataTable>,
}

/// The S3 Metadata configuration; `None` when the bucket has none.
// shortcut: S3 documents no error code for a bucket without the
// configuration; the likely codes are matched, any other shows as unavailable.
pub(super) async fn read(client: &Client, bucket: &str) -> Part<Option<Metadata>> {
    part(
        &[
            "NoSuchMetadataConfiguration",
            "MetadataConfigurationNotFoundError",
            "NoSuchMetadataTableConfiguration",
        ],
        || None,
        client
            .get_bucket_metadata_configuration()
            .bucket(bucket)
            .send(),
        |out| {
            let result = out
                .get_bucket_metadata_configuration_result()?
                .metadata_configuration_result()?;
            let mut tables = Vec::new();
            if let Some(j) = result.journal_table_configuration_result() {
                tables.push(MetadataTable {
                    kind: "Journal".into(),
                    status: j.table_status().to_string(),
                    name: j.table_name().to_string(),
                    arn: j.table_arn().unwrap_or_default().to_string(),
                    expires_after_days: j
                        .record_expiration()
                        .filter(|e| e.expiration().as_str() == "ENABLED")
                        .and_then(|e| e.days()),
                });
            }
            if let Some(i) = result.inventory_table_configuration_result() {
                tables.push(MetadataTable {
                    kind: "Live inventory".into(),
                    status: i
                        .table_status()
                        .unwrap_or_else(|| i.configuration_state().as_str())
                        .to_string(),
                    name: i.table_name().unwrap_or_default().to_string(),
                    arn: i.table_arn().unwrap_or_default().to_string(),
                    expires_after_days: None,
                });
            }
            Some(Metadata {
                table_bucket: result
                    .destination_result()
                    .and_then(|d| d.table_bucket_arn())
                    .unwrap_or_default()
                    .to_string(),
                tables,
            })
        },
    )
    .await
}
