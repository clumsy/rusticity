//! The versions of the objects of one folder, as the console shows them
//! with "Show versions" on: ListObjectVersions with the folder as the prefix
//! and `/` as the delimiter. Only the listing is read, never an object.
use super::S3Client;
use crate::time::utc;
use anyhow::Result;

/// The pages read before the listing stops.
const PAGES: usize = 10;

/// One row: a folder, a version of an object, or a delete marker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionEntry {
    pub key: String,
    pub folder: bool,
    pub delete_marker: bool,
    pub version_id: String,
    pub latest: bool,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub last_modified: String,
    pub size: Option<i64>,
    pub storage_class: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionListing {
    /// Folders first, then by key, the newest version of a key first.
    pub entries: Vec<VersionEntry>,
    /// More than [`PAGES`] pages of versions: the rest is not read.
    pub truncated: bool,
}

impl S3Client {
    pub async fn list_versions(
        &self,
        bucket: &str,
        region: &str,
        prefix: &str,
    ) -> Result<VersionListing> {
        let region = if region.is_empty() {
            self.get_bucket_location(bucket).await?
        } else {
            region.to_string()
        };
        let client = self.config.s3_client_with_region(&region).await;
        let mut listing = VersionListing::default();
        let (mut key_marker, mut version_marker) = (None, None);
        for page in 0..PAGES {
            let mut request = client
                .list_object_versions()
                .bucket(bucket)
                .delimiter("/")
                .set_key_marker(key_marker)
                .set_version_id_marker(version_marker);
            if !prefix.is_empty() {
                request = request.prefix(prefix);
            }
            let out = crate::call::bounded("S3 ListObjectVersions", request.send()).await?;
            for p in out.common_prefixes() {
                if let Some(key) = p.prefix() {
                    listing.entries.push(VersionEntry {
                        key: key.to_string(),
                        folder: true,
                        ..Default::default()
                    });
                }
            }
            for v in out.versions() {
                listing.entries.push(VersionEntry {
                    key: v.key().unwrap_or_default().to_string(),
                    version_id: v.version_id().unwrap_or_default().to_string(),
                    latest: v.is_latest().unwrap_or_default(),
                    last_modified: utc(v.last_modified()),
                    size: v.size(),
                    storage_class: v
                        .storage_class()
                        .map(|c| c.as_str().to_string())
                        .unwrap_or_default(),
                    ..Default::default()
                });
            }
            for m in out.delete_markers() {
                listing.entries.push(VersionEntry {
                    key: m.key().unwrap_or_default().to_string(),
                    delete_marker: true,
                    version_id: m.version_id().unwrap_or_default().to_string(),
                    latest: m.is_latest().unwrap_or_default(),
                    last_modified: utc(m.last_modified()),
                    ..Default::default()
                });
            }
            if out.is_truncated() != Some(true) {
                break;
            }
            if page + 1 == PAGES {
                listing.truncated = true;
                break;
            }
            key_marker = out.next_key_marker().map(str::to_string);
            version_marker = out.next_version_id_marker().map(str::to_string);
        }
        listing.entries.sort_by(|a, b| {
            b.folder
                .cmp(&a.folder)
                .then_with(|| a.key.cmp(&b.key))
                .then_with(|| b.last_modified.cmp(&a.last_modified))
        });
        Ok(listing)
    }
}

#[cfg(test)]
mod tests;
