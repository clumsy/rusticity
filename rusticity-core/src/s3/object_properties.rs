//! The page of one object: HeadObject, its tags, its ACL and its versions,
//! each failing on its own except HeadObject. The body of the object is
//! never read.
use super::properties::{grantee, AclGrant, Part};
use super::S3Client;
use crate::time::utc;
use anyhow::Result;
use aws_sdk_s3::types::ChecksumMode;

/// The most pages of versions read before the list stops.
const VERSION_PAGES: usize = 100;

/// One version of the object, or a delete marker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectVersionRow {
    pub version_id: String,
    pub delete_marker: bool,
    pub latest: bool,
    pub last_modified: String,
    pub size: Option<i64>,
    pub storage_class: String,
}

/// The owner and grants of the object ACL.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectAcl {
    /// The display name, or the canonical ID, of the owner.
    pub owner: String,
    pub grants: Vec<AclGrant>,
}

/// One metadata entry of an object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataEntry {
    /// `System defined` or `User defined`.
    pub kind: String,
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectProperties {
    pub region: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub last_modified: String,
    pub size: Option<i64>,
    pub content_type: String,
    pub etag: String,
    pub version_id: String,
    /// `STANDARD` when the API leaves it out.
    pub storage_class: String,
    pub encryption: String,
    pub kms_key: String,
    pub bucket_key: Option<bool>,
    /// The checksum algorithm and its value, as returned.
    pub checksums: Vec<(String, String)>,
    pub metadata: Vec<MetadataEntry>,
    /// `GOVERNANCE` or `COMPLIANCE`.
    pub lock_mode: String,
    pub lock_until: String,
    /// `ON` or `OFF`.
    pub legal_hold: String,
    /// `COMPLETE`, `PENDING`, `FAILED` or `REPLICA`.
    pub replication_status: String,
    pub expiration: String,
    pub tags: Part<Vec<(String, String)>>,
    pub acl: Part<ObjectAcl>,
    /// Newest first.
    pub versions: Part<Vec<ObjectVersionRow>>,
}

impl S3Client {
    /// The page of the object `key` of `bucket` in `region` (empty: look the
    /// Region up first).
    pub async fn object_properties(
        &self,
        bucket: &str,
        region: &str,
        key: &str,
    ) -> Result<ObjectProperties> {
        let region = if region.is_empty() {
            self.get_bucket_location(bucket).await?
        } else {
            region.to_string()
        };
        let client = self.config.s3_client_with_region(&region).await;
        let head = client
            .head_object()
            .bucket(bucket)
            .key(key)
            .checksum_mode(ChecksumMode::Enabled)
            .send();
        let tags = crate::call::section(
            "S3 GetObjectTagging",
            client.get_object_tagging().bucket(bucket).key(key).send(),
        );
        let acl = crate::call::section(
            "S3 GetObjectAcl",
            client.get_object_acl().bucket(bucket).key(key).send(),
        );
        let versions = async {
            let mut rows = Vec::new();
            let (mut key_marker, mut version_marker) = (None, None);
            'pages: for _ in 0..VERSION_PAGES {
                let page = crate::call::section(
                    "S3 ListObjectVersions",
                    client
                        .list_object_versions()
                        .bucket(bucket)
                        .prefix(key)
                        .set_key_marker(key_marker)
                        .set_version_id_marker(version_marker)
                        .send(),
                )
                .await?;
                for v in page.versions() {
                    if v.key() != Some(key) {
                        break 'pages;
                    }
                    rows.push(ObjectVersionRow {
                        version_id: v.version_id().unwrap_or_default().to_string(),
                        delete_marker: false,
                        latest: v.is_latest().unwrap_or_default(),
                        last_modified: utc(v.last_modified()),
                        size: v.size(),
                        storage_class: v
                            .storage_class()
                            .map(|c| c.as_str().to_string())
                            .unwrap_or_default(),
                    });
                }
                for m in page.delete_markers() {
                    if m.key() == Some(key) {
                        rows.push(ObjectVersionRow {
                            version_id: m.version_id().unwrap_or_default().to_string(),
                            delete_marker: true,
                            latest: m.is_latest().unwrap_or_default(),
                            last_modified: utc(m.last_modified()),
                            ..Default::default()
                        });
                    }
                }
                if page.is_truncated() != Some(true) {
                    break;
                }
                key_marker = page.next_key_marker().map(str::to_string);
                version_marker = page.next_version_id_marker().map(str::to_string);
            }
            // Newest first; the listing is by key, then newest first, but a
            // version and a delete marker come in separate lists.
            rows.sort_by(|a, b| b.last_modified.cmp(&a.last_modified));
            Ok::<_, String>(rows)
        };
        let (head, tags, acl, versions) = tokio::join!(
            crate::call::bounded("S3 HeadObject", head),
            tags,
            acl,
            versions
        );
        let head = head?;
        let mut metadata = Vec::new();
        for (key, value) in [
            ("Content-Type", head.content_type()),
            ("Content-Disposition", head.content_disposition()),
            ("Cache-Control", head.cache_control()),
            ("Content-Encoding", head.content_encoding()),
            ("Content-Language", head.content_language()),
            ("Expires", head.expires_string()),
            (
                "x-amz-website-redirect-location",
                head.website_redirect_location(),
            ),
        ] {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                metadata.push(MetadataEntry {
                    kind: "System defined".into(),
                    key: key.into(),
                    value: value.into(),
                });
            }
        }
        let mut user: Vec<_> = head
            .metadata()
            .into_iter()
            .flatten()
            .map(|(k, v)| MetadataEntry {
                kind: "User defined".into(),
                key: format!("x-amz-meta-{k}"),
                value: v.clone(),
            })
            .collect();
        user.sort_by(|a, b| a.key.cmp(&b.key));
        metadata.extend(user);
        let checksums = [
            ("CRC-32", head.checksum_crc32()),
            ("CRC-32C", head.checksum_crc32_c()),
            ("CRC-64/NVME", head.checksum_crc64_nvme()),
            ("SHA-1", head.checksum_sha1()),
            ("SHA-256", head.checksum_sha256()),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_string(), value?.to_string())))
        .collect();
        let owner_of = |acl: &aws_sdk_s3::operation::get_object_acl::GetObjectAclOutput| {
            acl.owner()
                .and_then(|o| o.display_name().or(o.id()))
                .unwrap_or_default()
                .to_string()
        };
        Ok(ObjectProperties {
            region,
            last_modified: utc(head.last_modified()),
            size: head.content_length(),
            content_type: head.content_type().unwrap_or_default().to_string(),
            etag: head
                .e_tag()
                .unwrap_or_default()
                .trim_matches('"')
                .to_string(),
            version_id: head.version_id().unwrap_or_default().to_string(),
            storage_class: head
                .storage_class()
                .map(|c| c.as_str().to_string())
                .unwrap_or_else(|| "STANDARD".into()),
            encryption: head
                .server_side_encryption()
                .map(|e| e.as_str().to_string())
                .unwrap_or_default(),
            kms_key: head.ssekms_key_id().unwrap_or_default().to_string(),
            bucket_key: head.bucket_key_enabled(),
            checksums,
            metadata,
            lock_mode: head
                .object_lock_mode()
                .map(|m| m.as_str().to_string())
                .unwrap_or_default(),
            lock_until: utc(head.object_lock_retain_until_date()),
            legal_hold: head
                .object_lock_legal_hold_status()
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            replication_status: head
                .replication_status()
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            expiration: head.expiration().unwrap_or_default().to_string(),
            tags: tags
                .map(|out| crate::tags::sorted(out.tag_set().iter().map(|t| (t.key(), t.value())))),
            acl: acl.map(|out| {
                let owner = out.owner().and_then(|o| o.id());
                ObjectAcl {
                    owner: owner_of(&out),
                    grants: out
                        .grants()
                        .iter()
                        .filter_map(|g| {
                            Some(AclGrant {
                                grantee: grantee(g.grantee()?, owner),
                                permission: g.permission()?.as_str().to_string(),
                            })
                        })
                        .collect(),
                }
            }),
            versions,
        })
    }
}

#[cfg(test)]
mod tests;
