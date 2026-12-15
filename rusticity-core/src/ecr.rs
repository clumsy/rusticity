pub mod detail;
pub mod repository;
pub mod scan;
use crate::config::AwsConfig;
use anyhow::Result;

#[derive(Clone, Debug, Default)]
pub struct EcrRepository {
    pub name: String,
    pub arn: String,
    /// Private repositories only; `None` when not returned.
    pub scan_on_push: Option<bool>,
    pub uri: String,
    pub created_at: String,
    pub tag_immutability: String,
    pub encryption_type: String,
}

#[derive(Clone, Debug, Default)]
pub struct EcrImage {
    pub tag: String,
    pub artifact_type: String,
    pub pushed_at: String,
    pub size_bytes: i64,
    pub uri: String,
    pub digest: String,
    pub last_pull_time: String,
    /// `Complete`, `Failed`, ... Empty when the image was never scanned.
    pub scan_status: String,
    /// Findings by severity, most severe first: `Critical: 1, High: 2`.
    pub vulnerabilities: String,
    /// `Active` or `Archived`, as returned.
    pub status: String,
}

/// `Critical: 1, High: 2`, most severe first; empty without findings.
fn severity_counts(summary: Option<&aws_sdk_ecr::types::ImageScanFindingsSummary>) -> String {
    let counts = summary.and_then(|s| s.finding_severity_counts());
    let Some(counts) = counts else {
        return String::new();
    };
    let mut counts: Vec<(&str, i32)> = counts.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let rank = |name: &str| {
        [
            "CRITICAL",
            "HIGH",
            "MEDIUM",
            "LOW",
            "INFORMATIONAL",
            "UNDEFINED",
        ]
        .iter()
        .position(|s| *s == name)
        .unwrap_or(usize::MAX)
    };
    counts.sort_by_key(|(name, _)| (rank(name), name.to_string()));
    counts
        .iter()
        .map(|(name, n)| {
            let name = name.to_lowercase();
            let mut chars = name.chars();
            let first: String = chars
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .collect();
            format!("{first}{}: {n}", chars.as_str())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub struct EcrClient {
    config: AwsConfig,
}

impl EcrClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    pub async fn list_private_repositories(&self) -> Result<Vec<EcrRepository>> {
        let client = self.config.ecr_client();

        let mut repositories = Vec::new();
        let mut next_token: Option<String> = None;

        loop {
            let mut request = client.describe_repositories();
            if let Some(token) = next_token {
                request = request.next_token(token);
            }

            let response = request.send().await?;

            if let Some(repos) = response.repositories {
                for repo in repos {
                    repositories.push(EcrRepository {
                        name: repo.repository_name.unwrap_or_default(),
                        arn: repo.repository_arn.unwrap_or_default(),
                        scan_on_push: repo.image_scanning_configuration.map(|c| c.scan_on_push),
                        uri: repo.repository_uri.unwrap_or_default(),
                        created_at: repo
                            .created_at
                            .map(|dt| {
                                dt.fmt(aws_smithy_types::date_time::Format::DateTime)
                                    .unwrap_or_default()
                            })
                            .unwrap_or_default(),
                        tag_immutability: repo
                            .image_tag_mutability
                            .map(|m| format!("{:?}", m))
                            .unwrap_or_default(),
                        encryption_type: repo
                            .encryption_configuration
                            .map(|e| {
                                let enc_type = format!("{:?}", e.encryption_type);
                                match enc_type.as_str() {
                                    "Aes256" => "AES256".to_string(),
                                    _ => enc_type,
                                }
                            })
                            .unwrap_or_default(),
                    });
                }
            }

            next_token = response.next_token;
            if next_token.is_none() {
                break;
            }
        }

        Ok(repositories)
    }

    pub async fn list_public_repositories(&self) -> Result<Vec<EcrRepository>> {
        let client = self.config.ecr_public_client();

        let mut repositories = Vec::new();
        let mut next_token: Option<String> = None;

        loop {
            let mut request = client.describe_repositories();
            if let Some(token) = next_token {
                request = request.next_token(token);
            }

            let response = request.send().await?;

            if let Some(repos) = response.repositories {
                for repo in repos {
                    repositories.push(EcrRepository {
                        name: repo.repository_name.unwrap_or_default(),
                        arn: repo.repository_arn.unwrap_or_default(),
                        scan_on_push: None,
                        uri: repo.repository_uri.unwrap_or_default(),
                        created_at: repo
                            .created_at
                            .map(|dt| {
                                dt.fmt(aws_smithy_types::date_time::Format::DateTime)
                                    .unwrap_or_default()
                            })
                            .unwrap_or_default(),
                        tag_immutability: String::new(),
                        encryption_type: String::new(),
                    });
                }
            }

            next_token = response.next_token;
            if next_token.is_none() {
                break;
            }
        }

        Ok(repositories)
    }

    pub async fn list_images(
        &self,
        repository_name: &str,
        repository_uri: &str,
    ) -> Result<Vec<EcrImage>> {
        let client = self.config.ecr_client();

        let mut images = Vec::new();
        let mut next_token: Option<String> = None;

        loop {
            let mut request = client.describe_images().repository_name(repository_name);
            if let Some(token) = next_token {
                request = request.next_token(token);
            }

            let response = request.send().await?;

            if let Some(image_details) = response.image_details {
                for image in image_details {
                    let scan_status = image
                        .image_scan_status
                        .as_ref()
                        .and_then(|s| s.status())
                        .map(|s| s.as_str().to_string())
                        .unwrap_or_default();
                    let vulnerabilities =
                        severity_counts(image.image_scan_findings_summary.as_ref());
                    let status = image
                        .image_status
                        .as_ref()
                        .map(|s| s.as_str().to_string())
                        .unwrap_or_default();
                    let tags = image.image_tags.unwrap_or_default();
                    let tag = tags
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "<untagged>".to_string());

                    let size_bytes = image.image_size_in_bytes.unwrap_or(0);

                    let uri = format!("{}:{}", repository_uri, tag);

                    images.push(EcrImage {
                        tag,
                        artifact_type: image.artifact_media_type.unwrap_or_default(),
                        pushed_at: image
                            .image_pushed_at
                            .map(|dt| {
                                dt.fmt(aws_smithy_types::date_time::Format::DateTime)
                                    .unwrap_or_default()
                            })
                            .unwrap_or_default(),
                        size_bytes,
                        uri,
                        digest: image.image_digest.unwrap_or_default(),
                        last_pull_time: image
                            .last_recorded_pull_time
                            .map(|dt| {
                                dt.fmt(aws_smithy_types::date_time::Format::DateTime)
                                    .unwrap_or_default()
                            })
                            .unwrap_or_default(),
                        scan_status,
                        vulnerabilities,
                        status,
                    });
                }
            }

            next_token = response.next_token;
            if next_token.is_none() {
                break;
            }
        }

        Ok(images)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn findings_read_most_severe_first_and_none_is_empty() {
        use aws_sdk_ecr::types::{FindingSeverity, ImageScanFindingsSummary};
        let summary = ImageScanFindingsSummary::builder()
            .finding_severity_counts(FindingSeverity::Low, 4)
            .finding_severity_counts(FindingSeverity::Critical, 1)
            .finding_severity_counts(FindingSeverity::High, 2)
            .build();
        assert_eq!(
            super::severity_counts(Some(&summary)),
            "Critical: 1, High: 2, Low: 4"
        );
        assert_eq!(super::severity_counts(None), "");
    }

    #[test]
    fn test_ecr_image_uri_format() {
        let repository_uri = "123456789012.dkr.ecr.us-east-1.amazonaws.com/my-repo";
        let tag = "v1.0.0";
        let expected_uri = "123456789012.dkr.ecr.us-east-1.amazonaws.com/my-repo:v1.0.0";

        let uri = format!("{}:{}", repository_uri, tag);
        assert_eq!(uri, expected_uri);
    }

    #[test]
    fn test_ecr_image_uri_with_untagged() {
        let repository_uri = "123456789012.dkr.ecr.us-east-1.amazonaws.com/my-repo";
        let tag = "<untagged>";
        let expected_uri = "123456789012.dkr.ecr.us-east-1.amazonaws.com/my-repo:<untagged>";

        let uri = format!("{}:{}", repository_uri, tag);
        assert_eq!(uri, expected_uri);
    }

    #[test]
    fn test_encryption_type_aes256_formatting() {
        let enc_type = "Aes256";
        let formatted = match enc_type {
            "Aes256" => "AES256".to_string(),
            _ => enc_type.to_string(),
        };
        assert_eq!(formatted, "AES256");
    }

    #[test]
    fn test_encryption_type_kms_unchanged() {
        let enc_type = "Kms";
        let formatted = match enc_type {
            "Aes256" => "AES256".to_string(),
            _ => enc_type.to_string(),
        };
        assert_eq!(formatted, "Kms");
    }
}
