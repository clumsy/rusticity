//! One AWS call bounded by [`TIMEOUT`], with the call and the SDK error
//! spelled out: the timeout and the error text every service read shares,
//! such as `CloudFront GetDistribution: AccessDenied: …` or
//! `ACM ListCertificates timed out after 30s`.
use anyhow::{anyhow, Result};
use aws_smithy_types::error::display::DisplayErrorContext;
use std::future::Future;
use std::time::Duration;

/// How long one call may take.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// `call`, bounded by [`TIMEOUT`]; `what` names the call in its error.
pub async fn bounded<T, E>(what: &str, call: impl Future<Output = Result<T, E>>) -> Result<T>
where
    E: std::error::Error,
{
    within(TIMEOUT, what, call).await.map_err(|e| anyhow!(e))
}

/// A page section read on its own, the first time its tab is shown: none
/// until then, then its rows or its error.
pub type Lazy<T> = Option<std::result::Result<T, String>>;

/// [`bounded`] for a section of a page that fails on its own: the error is
/// its message.
pub async fn section<T, E>(
    what: &str,
    call: impl Future<Output = Result<T, E>>,
) -> std::result::Result<T, String>
where
    E: std::error::Error,
{
    within(TIMEOUT, what, call).await
}

async fn within<T, E>(
    timeout: Duration,
    what: &str,
    call: impl Future<Output = Result<T, E>>,
) -> std::result::Result<T, String>
where
    E: std::error::Error,
{
    match tokio::time::timeout(timeout, call).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(format!("{what}: {}", DisplayErrorContext(error))),
        Err(_) => Err(format!("{what} timed out after {}s", timeout.as_secs())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Denied;

    impl std::fmt::Display for Denied {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("AccessDenied: not authorized")
        }
    }

    impl std::error::Error for Denied {}

    #[tokio::test]
    async fn a_call_returns_its_value_or_its_error_named_by_the_call() {
        let ok = bounded("ACM ListCertificates", async { Ok::<_, Denied>(7) }).await;
        assert_eq!(ok.unwrap(), 7);
        let error = bounded("ACM ListCertificates", async { Err::<(), _>(Denied) })
            .await
            .unwrap_err()
            .to_string();
        // The SDK error context follows the call name.
        let named = "ACM ListCertificates: AccessDenied: not authorized";
        assert!(error.starts_with(named), "{error}");
        let tags = section("ACM ListTagsForCertificate", async { Err::<(), _>(Denied) }).await;
        let tags = tags.unwrap_err();
        let named = "ACM ListTagsForCertificate: AccessDenied: not authorized";
        assert!(tags.starts_with(named), "{tags}");
    }

    #[tokio::test]
    async fn a_call_past_its_timeout_says_how_long_it_waited() {
        let slow = within(
            Duration::from_secs(1),
            "SSM DescribeParameters",
            std::future::pending::<Result<(), Denied>>(),
        );
        let started = std::time::Instant::now();
        assert_eq!(
            slow.await,
            Err("SSM DescribeParameters timed out after 1s".into())
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(TIMEOUT, Duration::from_secs(30));
    }
}
