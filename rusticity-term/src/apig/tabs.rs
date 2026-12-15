//! The tabs of an entered API next to its Resources or Routes tree: Stages,
//! Deployments, Authorizers, Integrations (HTTP and WebSocket), Models and
//! Gateway responses (REST). One read fills them all with the tree, each
//! table failing on its own. See `rusticity_core::apig::ApiExtras`.
use crate::{
    common::CyclicEnum,
    spec_table::{Spec, Table},
    ui::{flag, number, words},
};
use rusticity_core::apig::{
    ApiExtras, Authorizer, Deployment, GatewayResponse, Integration, Model, Stage,
};

pub(crate) const STAGE_COLUMNS: Spec<Stage> = &[
    ("Stage name", |s| s.name.clone()),
    ("Deployment ID", |s| s.deployment_id.clone()),
    ("Description", |s| s.description.clone()),
    ("Invoke URL", |s| s.invoke_url.clone()),
    ("Automatic deployment", |s| flag::enabled(s.auto_deploy)),
    ("Cache cluster", |s| flag::enabled(s.cache_cluster)),
    ("X-Ray tracing", |s| flag::enabled(s.tracing)),
    ("Created", |s| time(&s.created)),
    ("Last updated", |s| time(&s.last_updated)),
];

pub(crate) const DEPLOYMENT_COLUMNS: Spec<Deployment> = &[
    ("Deployment ID", |d| d.id.clone()),
    ("Description", |d| d.description.clone()),
    ("Created", |d| time(&d.created)),
    ("Automatic deployment", |d| flag::yes_no(d.auto_deployed)),
    ("Status", |d| words::sentence(&d.status)),
    ("Status message", |d| d.status_message.clone()),
];

pub(crate) const AUTHORIZER_COLUMNS: Spec<Authorizer> = &[
    ("Name", |a| a.name.clone()),
    ("Authorizer ID", |a| a.id.clone()),
    ("Type", |a| a.kind.clone()),
    ("Identity source", |a| a.identity_source.clone()),
    ("Authorizer URI", |a| a.uri.clone()),
    ("Cache TTL", |a| number::unit(a.ttl_seconds, "seconds")),
    ("User pools or issuer", |a| a.providers.clone()),
];

pub(crate) const INTEGRATION_COLUMNS: Spec<Integration> = &[
    ("Integration ID", |i| i.id.clone()),
    ("Integration type", |i| i.kind.clone()),
    ("Integration URI", |i| i.uri.clone()),
    ("Method", |i| i.method.clone()),
    ("Payload format version", |i| i.payload_format.clone()),
    ("Timeout", |i| number::unit(i.timeout_ms, "ms")),
    ("Connection type", |i| words::sentence(&i.connection_type)),
    ("Description", |i| i.description.clone()),
];

pub(crate) const MODEL_COLUMNS: Spec<Model> = &[
    ("Name", |m| m.name.clone()),
    ("Model ID", |m| m.id.clone()),
    ("Content type", |m| m.content_type.clone()),
    ("Description", |m| m.description.clone()),
];

pub(crate) const RESPONSE_COLUMNS: Spec<GatewayResponse> = &[
    ("Response type", |r| r.response_type.clone()),
    ("Status code", |r| r.status_code.clone()),
    ("Default", |r| flag::yes_no(Some(r.default_response))),
];

fn time(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        crate::common::format_iso_timestamp(value)
    }
}

/// Tabs of an entered API, in console order. The first is the tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApiTab {
    #[default]
    Tree,
    Stages,
    Deployments,
    Authorizers,
    Integrations,
    Models,
    GatewayResponses,
}

impl CyclicEnum for ApiTab {
    const ALL: &'static [Self] = &[
        Self::Tree,
        Self::Stages,
        Self::Deployments,
        Self::Authorizers,
        Self::Integrations,
        Self::Models,
        Self::GatewayResponses,
    ];
}

impl ApiTab {
    /// The tabs of an API: REST APIs have Gateway responses, the others
    /// Integrations.
    pub fn of(rest: bool) -> Vec<Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(|t| match t {
                Self::Integrations => !rest,
                Self::GatewayResponses => rest,
                _ => true,
            })
            .collect()
    }

    pub fn name(self, rest: bool) -> &'static str {
        match self {
            Self::Tree if rest => "Resources",
            Self::Tree => "Routes",
            Self::Stages => "Stages",
            Self::Deployments => "Deployments",
            Self::Authorizers => "Authorizers",
            Self::Integrations => "Integrations",
            Self::Models => "Models",
            Self::GatewayResponses => "Gateway responses",
        }
    }

    /// The next tab of an API with these tabs.
    pub fn step(self, rest: bool, forward: bool) -> Self {
        let tabs = Self::of(rest);
        let at = tabs.iter().position(|t| *t == self).unwrap_or(0);
        let next = if forward {
            (at + 1) % tabs.len()
        } else {
            (at + tabs.len() - 1) % tabs.len()
        };
        tabs[next]
    }
}

/// The tables of an entered API, empty until its read is in.
pub struct Tables {
    pub(crate) stages: Table<Stage>,
    pub(crate) deployments: Table<Deployment>,
    pub(crate) authorizers: Table<Authorizer>,
    pub(crate) integrations: Table<Integration>,
    pub(crate) models: Table<Model>,
    pub(crate) responses: Table<GatewayResponse>,
    /// What the read returned, for each table's own error.
    pub(crate) read: Option<ApiExtras>,
}

impl Default for Tables {
    fn default() -> Self {
        let shown = |t: Table<Stage>| {
            t.showing(&[
                "Stage name",
                "Deployment ID",
                "Description",
                "Invoke URL",
                "Last updated",
            ])
        };
        Self {
            stages: shown(Table::new(STAGE_COLUMNS)),
            deployments: Table::new(DEPLOYMENT_COLUMNS),
            authorizers: Table::new(AUTHORIZER_COLUMNS),
            integrations: Table::new(INTEGRATION_COLUMNS),
            models: Table::new(MODEL_COLUMNS),
            responses: Table::new(RESPONSE_COLUMNS),
            read: None,
        }
    }
}

impl Tables {
    pub(crate) fn clear(&mut self) {
        self.stages.clear();
        self.deployments.clear();
        self.authorizers.clear();
        self.integrations.clear();
        self.models.clear();
        self.responses.clear();
        self.read = None;
    }

    pub(crate) fn fill(&mut self, extras: &ApiExtras) {
        self.stages.rows.items = extras.stages.clone().unwrap_or_default().into();
        self.deployments.rows.items = extras.deployments.clone().unwrap_or_default().into();
        self.authorizers.rows.items = extras.authorizers.clone().unwrap_or_default().into();
        self.integrations.rows.items = extras.integrations.clone().unwrap_or_default().into();
        self.models.rows.items = extras.models.clone().unwrap_or_default().into();
        self.responses.rows.items = extras.gateway_responses.clone().unwrap_or_default().into();
        self.read = Some(extras.clone());
    }

    /// Why the table of `tab` is unavailable.
    pub(crate) fn error(&self, tab: ApiTab) -> Option<&str> {
        let read = self.read.as_ref()?;
        let error = match tab {
            ApiTab::Tree => return None,
            ApiTab::Stages => read.stages.as_ref().err(),
            ApiTab::Deployments => read.deployments.as_ref().err(),
            ApiTab::Authorizers => read.authorizers.as_ref().err(),
            ApiTab::Integrations => read.integrations.as_ref().err(),
            ApiTab::Models => read.models.as_ref().err(),
            ApiTab::GatewayResponses => read.gateway_responses.as_ref().err(),
        };
        error.map(String::as_str)
    }
}
