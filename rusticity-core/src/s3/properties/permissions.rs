//! The Permissions tab of one bucket: block public access, the bucket
//! policy, Object Ownership, the ACL and CORS, each from its own read.
use super::{part, Part};
use aws_sdk_s3::Client;

/// The four Block Public Access settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublicAccess {
    pub block_public_acls: bool,
    pub ignore_public_acls: bool,
    pub block_public_policy: bool,
    pub restrict_public_buckets: bool,
}

/// One permission of the bucket ACL, to one grantee as the console names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AclGrant {
    /// `Bucket owner (your AWS account)`, `Everyone (public access)`,
    /// `Authenticated users group (anyone with an AWS account)`,
    /// `S3 log delivery group`, or the canonical ID or email address.
    pub grantee: String,
    /// `READ`, `WRITE`, `READ_ACP`, `WRITE_ACP` or `FULL_CONTROL`.
    pub permission: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CorsRule {
    pub origins: Vec<String>,
    pub methods: Vec<String>,
    pub headers: Vec<String>,
    pub expose_headers: Vec<String>,
    pub max_age: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permissions {
    /// `None`: the bucket has no Block Public Access configuration.
    pub public_access: Part<Option<PublicAccess>>,
    /// The policy document as the API returns it; `None` without a policy.
    pub policy: Part<Option<String>>,
    /// Whether the policy makes the bucket public; `None` without a policy.
    pub policy_status: Part<Option<bool>>,
    /// `BucketOwnerEnforced`, `BucketOwnerPreferred` or `ObjectWriter`.
    pub ownership: Part<Option<String>>,
    pub acl: Part<Vec<AclGrant>>,
    pub cors: Part<Vec<CorsRule>>,
}

pub(crate) fn grantee(g: &aws_sdk_s3::types::Grantee, owner: Option<&str>) -> String {
    match g.uri() {
        Some(uri) if uri.ends_with("/global/AllUsers") => "Everyone (public access)".into(),
        Some(uri) if uri.ends_with("/global/AuthenticatedUsers") => {
            "Authenticated users group (anyone with an AWS account)".into()
        }
        Some(uri) if uri.ends_with("/s3/LogDelivery") => "S3 log delivery group".into(),
        Some(uri) => uri.to_string(),
        None if g.id().is_some() && g.id() == owner => "Bucket owner (your AWS account)".into(),
        None => g
            .display_name()
            .or(g.email_address())
            .or(g.id())
            .unwrap_or_default()
            .to_string(),
    }
}

pub(super) async fn read(client: &Client, bucket: &str) -> Permissions {
    let public_access = part(
        &["NoSuchPublicAccessBlockConfiguration"],
        || None,
        client.get_public_access_block().bucket(bucket).send(),
        |out| {
            out.public_access_block_configuration()
                .map(|c| PublicAccess {
                    block_public_acls: c.block_public_acls().unwrap_or_default(),
                    ignore_public_acls: c.ignore_public_acls().unwrap_or_default(),
                    block_public_policy: c.block_public_policy().unwrap_or_default(),
                    restrict_public_buckets: c.restrict_public_buckets().unwrap_or_default(),
                })
        },
    );
    let policy = part(
        &["NoSuchBucketPolicy"],
        || None,
        client.get_bucket_policy().bucket(bucket).send(),
        |out| out.policy().map(str::to_string),
    );
    let policy_status = part(
        &["NoSuchBucketPolicy"],
        || None,
        client.get_bucket_policy_status().bucket(bucket).send(),
        |out| out.policy_status().and_then(|s| s.is_public()),
    );
    let ownership = part(
        &["OwnershipControlsNotFoundError"],
        || None,
        client.get_bucket_ownership_controls().bucket(bucket).send(),
        |out| {
            out.ownership_controls()
                .and_then(|c| c.rules().first())
                .map(|r| r.object_ownership().as_str().to_string())
        },
    );
    let acl = part(
        &[],
        Vec::new,
        client.get_bucket_acl().bucket(bucket).send(),
        |out| {
            let owner = out.owner().and_then(|o| o.id());
            out.grants()
                .iter()
                .filter_map(|g| {
                    Some(AclGrant {
                        grantee: grantee(g.grantee()?, owner),
                        permission: g.permission()?.as_str().to_string(),
                    })
                })
                .collect()
        },
    );
    let cors = part(
        &["NoSuchCORSConfiguration"],
        Vec::new,
        client.get_bucket_cors().bucket(bucket).send(),
        |out| {
            out.cors_rules()
                .iter()
                .map(|r| CorsRule {
                    origins: r.allowed_origins().to_vec(),
                    methods: r.allowed_methods().to_vec(),
                    headers: r.allowed_headers().to_vec(),
                    expose_headers: r.expose_headers().to_vec(),
                    max_age: r.max_age_seconds(),
                })
                .collect()
        },
    );
    let (public_access, policy, policy_status, ownership, acl, cors) =
        tokio::join!(public_access, policy, policy_status, ownership, acl, cors);
    Permissions {
        public_access,
        policy,
        policy_status,
        ownership,
        acl,
        cors,
    }
}
