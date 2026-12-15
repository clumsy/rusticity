//! Read-only CodeConnections connections, as the console Connections list
//! and connection page show them: ListConnections, every page; then one
//! connection with GetConnection and its tags (ListTagsForResource), the
//! tags failing on their own. Nothing is ever created, authorized or
//! deleted, and no token or provider credential is read.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_codeconnections::types::Connection as SdkConnection;

/// The pages read before a list stops.
const PAGES: usize = 500;

/// One connection, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Connection {
    pub name: String,
    pub arn: String,
    /// `Bitbucket`, `GitHub`, `GitHubEnterpriseServer`, `GitLab`,
    /// `GitLabSelfManaged`, as the API spells them.
    pub provider: String,
    /// `PENDING`, `AVAILABLE` or `ERROR`.
    pub status: String,
    pub owner_account: String,
    pub host_arn: String,
}

/// The host of a connection to a self-managed provider.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Host {
    pub name: String,
    pub arn: String,
    pub provider: String,
    pub endpoint: String,
    /// `PENDING`, `AVAILABLE`, `VPC_CONFIG_DELETING`, ...
    pub status: String,
}

/// The page of one connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionDetail {
    pub connection: Connection,
    /// `None` when the connection has no host; the error alone when the
    /// read failed.
    pub host: std::result::Result<Option<Host>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn connection(c: &SdkConnection) -> Connection {
    Connection {
        name: text(c.connection_name()),
        arn: text(c.connection_arn()),
        provider: text(c.provider_type().map(|p| p.as_str())),
        status: text(c.connection_status().map(|s| s.as_str())),
        owner_account: text(c.owner_account_id()),
        host_arn: text(c.host_arn()),
    }
}

pub struct CodeConnectionsClient {
    config: AwsConfig,
}

impl CodeConnectionsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every connection, by name.
    pub async fn list_connections(&self) -> Result<Vec<Connection>> {
        let client = self.config.codeconnections_client();
        let what = "CodeConnections ListConnections";
        let mut connections: Vec<Connection> =
            every_page(what, PAGES, anyhow::Error::msg, |token| {
                let call = client.list_connections().set_next_token(token).send();
                async move {
                    let page = bounded(what, call).await?;
                    let rows = page.connections().iter().map(connection).collect();
                    Ok((rows, page.next_token().map(str::to_string)))
                }
            })
            .await?;
        connections.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.arn.cmp(&b.arn)));
        Ok(connections)
    }

    /// The connection `arn`, read fresh.
    pub async fn connection(&self, arn: &str) -> Result<Connection> {
        let call = self
            .config
            .codeconnections_client()
            .get_connection()
            .connection_arn(arn)
            .send();
        let out = bounded("CodeConnections GetConnection", call).await?;
        out.connection()
            .filter(|c| !c.connection_arn().unwrap_or_default().is_empty())
            .map(connection)
            .ok_or_else(|| anyhow!("CodeConnections connection not found or not accessible: {arn}"))
    }

    async fn host(&self, arn: &str) -> std::result::Result<Option<Host>, String> {
        if arn.is_empty() {
            return Ok(None);
        }
        let call = self
            .config
            .codeconnections_client()
            .get_host()
            .host_arn(arn)
            .send();
        let out = section("CodeConnections GetHost", call).await?;
        Ok(Some(Host {
            name: text(out.name()),
            arn: arn.to_string(),
            provider: text(out.provider_type().map(|p| p.as_str())),
            endpoint: text(out.provider_endpoint()),
            status: text(out.status()),
        }))
    }

    async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let call = self
            .config
            .codeconnections_client()
            .list_tags_for_resource()
            .resource_arn(arn)
            .send();
        let out = section("CodeConnections ListTagsForResource", call).await?;
        Ok(crate::tags::sorted(
            out.tags().iter().map(|t| (t.key(), t.value())),
        ))
    }

    /// The page of the connection `arn`: the connection and its tags.
    pub async fn connection_details(&self, arn: &str) -> Result<ConnectionDetail> {
        let (connection, tags) = tokio::join!(self.connection(arn), self.tags(arn));
        let connection = connection?;
        let host = self.host(&connection.host_arn).await;
        Ok(ConnectionDetail {
            connection,
            host,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
