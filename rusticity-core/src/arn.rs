//! ARNs built from the AWS context in use: the one place that knows the
//! partition of a Region or caller and how a regional ARN is spelled.
use crate::config::AwsConfig;

/// The partition of `region`: `aws-cn` for `cn-north-1`, `aws` for a
/// Region it does not know.
pub fn partition_for_region(region: &str) -> &'static str {
    if region.starts_with("cn-") {
        "aws-cn"
    } else if region.starts_with("us-gov-") {
        "aws-us-gov"
    } else if region.starts_with("us-isob-") {
        "aws-iso-b"
    } else if region.starts_with("us-iso-") {
        "aws-iso"
    } else if region.starts_with("eu-isoe-") {
        "aws-iso-e"
    } else if region.starts_with("us-isof-") {
        "aws-iso-f"
    } else {
        "aws"
    }
}

/// The partition of the caller role, else of the Region in use.
pub fn partition(config: &AwsConfig) -> &str {
    config
        .role_arn
        .strip_prefix("arn:")
        .and_then(|arn| arn.split(':').next())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| partition_for_region(&config.region))
}

/// `arn:{partition}:{service}:{region}:{account}:{resource}`, the parts
/// as given, any of them empty.
pub fn format(config: &AwsConfig, service: &str, region: &str, resource: &str) -> String {
    format!(
        "arn:{}:{service}:{region}:{}:{resource}",
        partition(config),
        config.account_id
    )
}

/// The ARN of `resource` of `service` in the Region and account in use;
/// empty while the account or the resource is unknown, never a guess.
pub fn regional(config: &AwsConfig, service: &str, resource: &str) -> String {
    if config.account_id.is_empty() || resource.is_empty() {
        return String::new();
    }
    format(config, service, &config.region, resource)
}

/// The ARN of the S3 bucket `location` names: `bucket`, `bucket/key` or
/// `s3://bucket/key`, in the partition in use; empty when it names none.
pub fn bucket(config: &AwsConfig, location: &str) -> String {
    let path = location.strip_prefix("s3://").unwrap_or(location);
    match path.split('/').next() {
        Some(name) if !name.is_empty() => format!("arn:{}:s3:::{name}", partition(config)),
        _ => String::new(),
    }
}

/// The ARN of the private ECR repository an image identifier
/// (`<account>.dkr.ecr.<region>.amazonaws.com/<name>:<tag>`) names; none
/// for any other image.
pub fn ecr_repository(config: &AwsConfig, image: &str) -> Option<String> {
    let (host, path) = image.split_once('/')?;
    let mut parts = host.split('.');
    let account = parts.next().filter(|a| a.len() == 12)?;
    let (dkr, ecr, region) = (parts.next()?, parts.next()?, parts.next()?);
    if dkr != "dkr" || ecr != "ecr" || region.is_empty() {
        return None;
    }
    let name = path.split(['@', ':']).next().filter(|n| !n.is_empty())?;
    Some(format!(
        "arn:{}:ecr:{region}:{account}:repository/{name}",
        partition(config)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(region: &str, account: &str, role_arn: &str) -> AwsConfig {
        let sdk = aws_config::SdkConfig::builder()
            .behavior_version(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new(region.to_string()))
            .build();
        let mut config = AwsConfig::from_sdk_config(sdk, region, account);
        config.role_arn = role_arn.into();
        config
    }

    #[test]
    fn a_region_names_its_partition() {
        for (region, partition) in [
            ("us-east-1", "aws"),
            ("cn-north-1", "aws-cn"),
            ("us-gov-west-1", "aws-us-gov"),
            ("us-iso-east-1", "aws-iso"),
            ("us-isob-east-1", "aws-iso-b"),
            ("eu-isoe-west-1", "aws-iso-e"),
            ("us-isof-south-1", "aws-iso-f"),
        ] {
            assert_eq!(partition_for_region(region), partition, "{region}");
        }
    }

    #[test]
    fn the_caller_role_names_the_partition_before_the_region() {
        let role = "arn:aws-us-gov:iam::123456789012:role/admin";
        assert_eq!(partition(&config("us-east-1", "", role)), "aws-us-gov");
        assert_eq!(partition(&config("cn-north-1", "", "")), "aws-cn");
    }

    #[test]
    fn a_bucket_arn_reads_a_name_a_path_or_an_s3_url() {
        let aws = config("us-east-2", "123456789012", "");
        for location in ["logs", "logs/2024/", "s3://logs/2024/a.py", "s3://logs"] {
            assert_eq!(bucket(&aws, location), "arn:aws:s3:::logs", "{location}");
        }
        assert_eq!(bucket(&aws, ""), "");
        assert_eq!(bucket(&aws, "s3://"), "");
        let china = config("cn-north-1", "123456789012", "");
        assert_eq!(bucket(&china, "s3://logs/a"), "arn:aws-cn:s3:::logs");
    }

    #[test]
    fn a_regional_arn_needs_the_account_and_the_resource() {
        let known = config("us-east-2", "123456789012", "");
        assert_eq!(
            regional(&known, "codepipeline", "web"),
            "arn:aws:codepipeline:us-east-2:123456789012:web"
        );
        assert_eq!(regional(&known, "codepipeline", ""), "");
        assert_eq!(
            regional(&config("us-east-2", "", ""), "codepipeline", "web"),
            ""
        );
        assert_eq!(
            format(
                &config("eu-west-1", "", ""),
                "ec2",
                "eu-west-1",
                "vpc/vpc-1"
            ),
            "arn:aws:ec2:eu-west-1::vpc/vpc-1",
            "the parts as given"
        );
    }
}
