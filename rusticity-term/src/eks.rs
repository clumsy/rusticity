//! EKS › Clusters: the read-only cluster list on the shared spec table,
//! filled by one tab-owned read, bounded by 30s per call. No cluster page
//! yet: Enter and Right expand a row, so clusters are not bookmarkable.
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    common::format_iso_timestamp,
    console::ConsoleUrl,
    elb::{keys, words},
    keymap::Action,
    spec_table::{Spec, Texts},
    vpc::list,
};
use ratatui::prelude::*;
use rusticity_core::{eks::EksCluster, EksClient};

/// The console columns, in console order. Its Actions column is a menu of
/// changes, not data, so it is not one.
pub(crate) const COLUMNS: Spec<EksCluster> = &[
    ("Cluster name", |c| c.name.clone()),
    ("Cluster ARN", |c| c.arn.clone()),
    ("API server endpoint", |c| c.endpoint.clone()),
    ("Status", |c| status(&c.status)),
    ("Kubernetes version", |c| c.version.clone()),
    ("Support period", support_period),
    ("Upgrade policy", |c| upgrade_policy(&c.support_type)),
    ("Created", |c| {
        if c.created.is_empty() {
            String::new()
        } else {
            format_iso_timestamp(&c.created)
        }
    }),
    ("Certificate authority", |c| c.certificate_authority.clone()),
    ("Provider", |c| provider(&c.connector_provider)),
    ("EKS Auto Mode", |c| match c.auto_mode {
        Some(true) => "Enabled".into(),
        Some(false) => "Disabled".into(),
        None => String::new(),
    }),
    ("VPC ID", |c| c.vpc_id.clone()),
    ("Cluster authentication mode", |c| {
        authentication_mode(&c.authentication_mode)
    }),
    ("Control plane scaling tier", |c| {
        scaling_tier(&c.scaling_tier)
    }),
    // A connected cluster runs outside AWS: nothing to say.
    ("Kubernetes control plane location", |c| {
        if c.on_outposts {
            "AWS Outposts".into()
        } else if c.connector_provider.is_empty() {
            "AWS Cloud".into()
        } else {
            String::new()
        }
    }),
];

/// `API_AND_CONFIG_MAP` -> `EKS API and ConfigMap`.
fn authentication_mode(mode: &str) -> String {
    match mode {
        "API" => "EKS API".into(),
        "API_AND_CONFIG_MAP" => "EKS API and ConfigMap".into(),
        "CONFIG_MAP" => "ConfigMap".into(),
        other => words(&other.to_lowercase()),
    }
}

/// `standard` -> `Standard`, `tier-xl` -> `XL`.
fn scaling_tier(tier: &str) -> String {
    match tier.strip_prefix("tier-") {
        Some(size) => size.to_uppercase(),
        None => words(tier),
    }
}

/// `ACTIVE` -> `✅ Active`; the states in between wait.
fn status(status: &str) -> String {
    match status {
        "" => String::new(),
        "ACTIVE" => "✅ Active".into(),
        "FAILED" => "Failed".into(),
        other => format!("⏳ {}", words(&other.to_lowercase())),
    }
}

/// From the support dates of the cluster version; `Unavailable` when they
/// were not read.
fn support_period(cluster: &EksCluster) -> String {
    let Some(support) = &cluster.support else {
        return "Unavailable".into();
    };
    match support.status.as_str() {
        "STANDARD_SUPPORT" => until("Standard support", &support.end_of_standard),
        "EXTENDED_SUPPORT" => until("Extended support", &support.end_of_extended),
        "UNSUPPORTED" => "Unsupported".into(),
        _ => String::new(),
    }
}

fn until(period: &str, date: &str) -> String {
    if date.is_empty() {
        period.into()
    } else {
        format!("{period} until {date}")
    }
}

/// `STANDARD` -> `Standard Support`, as the console column says.
fn upgrade_policy(support_type: &str) -> String {
    match support_type {
        "STANDARD" => "Standard Support".into(),
        "EXTENDED" => "Extended Support".into(),
        other => words(&other.to_lowercase()),
    }
}

/// An EKS cluster has no connector; a connected one names its provider.
fn provider(connector: &str) -> String {
    match connector {
        "" => "EKS".into(),
        "EKS_ANYWHERE" => "EKS Anywhere".into(),
        "OPENSHIFT" => "OpenShift".into(),
        "GKE" | "AKS" | "EC2" => connector.into(),
        other => words(&other.to_lowercase()),
    }
}

/// Embedded at `app.eks_state`.
pub type State = list::State<EksCluster>;

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::State::new(list::table(COLUMNS, &all, "Cluster name"), |c| &c.name)
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::EksClusters
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:eks-clusters")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.eks_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.eks_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.eks_state
        .selected()
        .map(|c| c.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.eks_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = crate::spec_table::on_yank(action, || selected_arn(app));
    let (state, keys) = keys!(app, eks_state, selected);
    crate::spec_table::input(&mut state.list, keys, action)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    active(app)
        && list::handle_action(
            app,
            list::Service {
                state,
                request,
                input,
            },
            action,
        )
}

/// Drive the list read; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let scope = scope(app);
    let read = EksClient::new(app.aws.config.clone());
    app.eks_state
        .drive(&scope, "EKS clusters read", async move {
            read.list_clusters().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["EKS".into(), "Clusters".into()]
}

/// The console Clusters page.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    ConsoleUrl::regional(region, "/eks/home")
        .query("region", region)
        .fragment("/clusters")
        .finish()
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.eks_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Clusters",
            placeholder: "Filter clusters",
            no_items: "No clusters in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        list::style,
        area,
    );
}

#[cfg(test)]
mod tests;
