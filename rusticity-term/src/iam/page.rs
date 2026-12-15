//! The page of an entered IAM user, role or group, read in the background
//! by its tab. Entering a page clears every tab and reads them all at once,
//! each on its own: a tab whose read fails shows its error, the others their
//! rows. The Access Advisor report behind Last accessed takes seconds, so it
//! has a read of its own and never holds the other tabs back. Leaving drops
//! the reads. Esc cancels the running reads, Ctrl+R reads the page again,
//! and a result is accepted only for the page and the AWS context it was
//! requested for. A policy opened from Permissions reads its document the
//! same way.
use super::{
    rows, GroupUser, LastAccessedService, Policy, RoleTag, SecurityCredential, UserGroup, UserTag,
};
use crate::{
    app::{App, Service, ViewMode},
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    keymap::{Action, Mode},
};
use rusticity_core::iam::page::{PagePolicy, PolicySource};
use rusticity_core::IamClient;
use std::time::Duration;

/// Bound on one read of a page, its Access Advisor report or a document.
const TIMEOUT: Duration = Duration::from_secs(90);

/// The user, role or group a page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entity {
    User(String),
    Role(String),
    Group(String),
}

impl Entity {
    fn key(&self) -> String {
        match self {
            Self::User(name) => format!("iam:user:{name}"),
            Self::Role(name) => format!("iam:role:{name}"),
            Self::Group(name) => format!("iam:group:{name}"),
        }
    }
}

/// What one page read returns: each tab it has, read on its own. Last
/// accessed has a read of its own (`State::access`).
#[derive(Debug, Default)]
pub(crate) struct Tabs {
    pub(crate) permissions: Option<Result<Vec<Policy>, String>>,
    pub(crate) groups: Option<Result<Vec<UserGroup>, String>>,
    pub(crate) users: Option<Result<Vec<GroupUser>, String>>,
    pub(crate) trust: Option<Result<String, String>>,
    pub(crate) credentials: Option<Vec<SecurityCredential>>,
    /// The Details fields a read of its own adds to the list row's.
    pub(crate) summary: Option<Vec<(&'static str, String)>>,
    pub(crate) tags: Option<Result<Vec<(String, String)>, String>>,
}

/// A tab of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Permissions,
    Groups,
    Users,
    Trust,
    Tags,
    Credentials,
    LastAccessed,
}

impl Tabs {
    fn error(&self, part: Part) -> Option<&str> {
        fn failed<T>(section: &Option<Result<T, String>>) -> Option<&str> {
            section.as_ref()?.as_ref().err().map(String::as_str)
        }
        match part {
            Part::Permissions => failed(&self.permissions),
            Part::Groups => failed(&self.groups),
            Part::Users => failed(&self.users),
            Part::Trust => failed(&self.trust),
            Part::Credentials => None,
            Part::Tags => failed(&self.tags),
            Part::LastAccessed => None,
        }
    }
}

/// The page on screen, if one is entered.
fn shown(app: &App) -> Option<Entity> {
    let state = &app.iam_state;
    match app.current_service {
        Service::IamUsers => state.current_user.clone().map(Entity::User),
        Service::IamRoles => state.current_role.clone().map(Entity::Role),
        Service::IamUserGroups => state.current_group.clone().map(Entity::Group),
        _ => None,
    }
}

fn scope(app: &App, entity: &Entity) -> ReadScope {
    ReadScope::from_app(app, entity.key())
}

fn access_scope(app: &App, entity: &Entity) -> ReadScope {
    ReadScope::from_app(app, format!("{}:last-accessed", entity.key()))
}

fn policy_scope(app: &App, source: &PolicySource) -> ReadScope {
    ReadScope::from_app(app, format!("iam:policy:{source:?}"))
}

/// The ARN of the page, from the list it was opened from.
fn arn(app: &App, entity: &Entity) -> Option<String> {
    let state = &app.iam_state;
    match entity {
        Entity::User(name) => state
            .users
            .items
            .iter()
            .find(|u| &u.user_name == name)
            .map(|u| u.arn.clone()),
        Entity::Role(name) => state
            .roles
            .items
            .iter()
            .find(|r| &r.role_name == name)
            .map(|r| r.arn.clone()),
        Entity::Group(name) => state
            .groups
            .items
            .iter()
            .find(|g| &g.group_name == name)
            .map(|g| g.arn.clone()),
    }
    .filter(|arn| !arn.is_empty())
}

pub fn active(app: &App) -> bool {
    app.service_selected && shown(app).is_some()
}

/// Empty every tab the page shows.
fn clear(state: &mut crate::ui::iam::State) {
    state.policies.items.clear();
    state.policies.reset();
    state.user_group_memberships.items.clear();
    state.user_group_memberships.reset();
    state.user_credentials.items.clear();
    state.user_credentials.reset();
    state.group_users.items.clear();
    state.group_users.reset();
    state.tags.items.clear();
    state.tags.reset();
    state.user_tags.items.clear();
    state.user_tags.reset();
    state.last_accessed_services.items.clear();
    state.last_accessed_services.reset();
    state.trust_policy_document.clear();
    state.trust_policy_scroll = 0;
}

/// Drop the page reads, the policy read and what they filled.
pub(crate) fn close(state: &mut crate::ui::iam::State) {
    state.page = None;
    state.access = None;
    state.policy = None;
    state.policy_source = None;
    state.current_policy = None;
    state.policy_document.clear();
    state.policy_scroll = 0;
    clear(state);
}

/// Clear the page and queue a read of every tab.
pub(crate) fn request(app: &mut App) {
    clear(&mut app.iam_state);
    let entity = shown(app);
    app.iam_state.page = entity
        .as_ref()
        .map(|entity| DetailRead::requested(scope(app, entity)));
    app.iam_state.access = entity.map(|entity| DetailRead::requested(access_scope(app, &entity)));
}

/// The Details fields the page read adds to the list row's, once read.
pub(crate) fn summary_fields(app: &App) -> Vec<(&'static str, String)> {
    app.iam_state
        .page
        .as_ref()
        .and_then(DetailRead::detail)
        .and_then(|tabs| tabs.summary.clone())
        .unwrap_or_default()
}

/// Tests: the tables hold a fresh read of the page on screen.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    if let Some(entity) = shown(app) {
        let page = scope(app, &entity);
        let access = access_scope(app, &entity);
        app.iam_state.page = Some(DetailRead::ready(page, Tabs::default()));
        app.iam_state.access = Some(DetailRead::ready(access, Vec::new()));
    }
}

/// The status of one tab of the page on screen, and why it failed: a tab
/// whose own read failed is Failed while the others are Ready.
pub(crate) fn part(app: &App, part: Part) -> (ReadStatus, Option<&str>) {
    if part == Part::LastAccessed {
        return match app.iam_state.access.as_ref() {
            Some(read) => (read.status(), read.error()),
            None => (ReadStatus::Idle, None),
        };
    }
    let Some(read) = app.iam_state.page.as_ref() else {
        return (ReadStatus::Idle, None);
    };
    let status = read.status();
    if !status.is_ready() {
        return (status, read.error());
    }
    match read.detail().and_then(|tabs| tabs.error(part)) {
        Some(error) => (ReadStatus::Failed, Some(error)),
        None => (status, None),
    }
}

/// Tests: `document`, read fresh from `source`, is on screen.
#[cfg(test)]
pub(crate) fn mark_policy_loaded(app: &mut App, source: PolicySource, document: &str) {
    let scope = policy_scope(app, &source);
    app.view_mode = ViewMode::PolicyView;
    app.iam_state.policy = Some(DetailRead::ready(scope, document.to_string()));
    app.iam_state.policy_source = Some(source);
    app.iam_state.policy_document = document.to_string();
}

/// The status of the policy document on screen, and why it failed.
pub(crate) fn policy_status(app: &App) -> (ReadStatus, Option<&str>) {
    match app.iam_state.policy.as_ref() {
        Some(read) => (read.status(), read.error()),
        None => (ReadStatus::Idle, None),
    }
}

/// Enter on a Permissions row: open its document and read it.
pub(crate) fn open_policy(app: &mut App, policy: &Policy) {
    let Some(source) = policy.source.clone() else {
        return;
    };
    app.iam_state.current_policy = Some(policy.policy_name.clone());
    app.iam_state.policy_scroll = 0;
    app.iam_state.policy_document.clear();
    app.view_mode = ViewMode::PolicyView;
    let scope = policy_scope(app, &source);
    app.iam_state.policy = Some(DetailRead::requested(scope));
    app.iam_state.policy_source = Some(source);
    app.update_current_tab_breadcrumb();
}

/// Esc on a policy document: back to the page it was opened from.
pub(crate) fn close_policy(app: &mut App) -> bool {
    if app.view_mode != ViewMode::PolicyView {
        return false;
    }
    app.view_mode = ViewMode::Detail;
    app.iam_state.current_policy = None;
    app.iam_state.policy = None;
    app.iam_state.policy_source = None;
    app.iam_state.policy_document.clear();
    app.iam_state.policy_scroll = 0;
    app.update_current_tab_breadcrumb();
    true
}

/// Cancel `read` if it runs; false when there is nothing to cancel.
fn cancel<D: Send + 'static>(read: Option<&mut DetailRead<D>>) -> bool {
    match read {
        Some(read) if read.is_busy() => {
            read.cancel();
            true
        }
        _ => false,
    }
}

/// Esc cancels the running reads; with nothing to cancel it goes back.
/// Ctrl+R reads the page, or the document on screen, again.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) || app.mode != Mode::Normal {
        return false;
    }
    let document = app.view_mode == ViewMode::PolicyView;
    match action {
        Action::GoBack => {
            let state = &mut app.iam_state;
            if document {
                cancel(state.policy.as_mut())
            } else {
                // Both, so Esc never leaves one of them reading.
                let page = cancel(state.page.as_mut());
                cancel(state.access.as_mut()) || page
            }
        }
        Action::Refresh => {
            if document {
                if let Some(source) = app.iam_state.policy_source.clone() {
                    app.iam_state.policy_document.clear();
                    let scope = policy_scope(app, &source);
                    app.iam_state.policy = Some(DetailRead::requested(scope));
                }
            } else {
                request(app);
            }
            true
        }
        _ => false,
    }
}

/// Keep the reads on the page on screen and drive them; called for the
/// owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let Some(entity) = shown(app) else {
        // No page entered (left, or the AWS context moved): no read and no
        // document outlives it.
        let open = app.view_mode == ViewMode::PolicyView;
        if open {
            app.view_mode = ViewMode::List;
        }
        let reads = app.iam_state.page.is_some()
            || app.iam_state.access.is_some()
            || app.iam_state.policy.is_some();
        if open || reads {
            close(&mut app.iam_state);
            return true;
        }
        return false;
    };
    let scope = scope(app, &entity);
    let access = access_scope(app, &entity);
    let mut changed = false;
    let state = &app.iam_state;
    if !state.page.as_ref().is_some_and(|r| r.matches_scope(&scope))
        || !state
            .access
            .as_ref()
            .is_some_and(|r| r.matches_scope(&access))
    {
        // Entered another page on this tab, or the AWS context moved.
        request(app);
        changed = true;
    }
    let config = app.aws.config.clone();
    let read = app.iam_state.page.as_mut().expect("requested above");
    let page = entity.clone();
    let (moved, arrived) = read
        .drive(&scope, "IAM page read failed", move || async move {
            match tokio::time::timeout(TIMEOUT, read_tabs(IamClient::new(config), page)).await {
                Ok(tabs) => Ok(Box::new(tabs)),
                Err(_) => Err(format!(
                    "IAM page read timed out after {}s",
                    TIMEOUT.as_secs()
                )),
            }
        })
        .await;
    if arrived {
        fill(&mut app.iam_state);
    }
    let config = app.aws.config.clone();
    let arn = arn(app, &entity);
    let read = app.iam_state.access.as_mut().expect("requested above");
    let (access_moved, access_arrived) = read
        .drive(&access, "Access Advisor read failed", move || async move {
            match tokio::time::timeout(TIMEOUT, last_accessed(IamClient::new(config), arn)).await {
                Ok(rows) => rows.map(Box::new),
                Err(_) => Err(format!(
                    "The Access Advisor read timed out after {}s",
                    TIMEOUT.as_secs()
                )),
            }
        })
        .await;
    if access_arrived {
        let state = &mut app.iam_state;
        state.last_accessed_services.items = state
            .access
            .as_ref()
            .and_then(DetailRead::detail)
            .cloned()
            .unwrap_or_default()
            .into();
        state.last_accessed_services.reset();
    }
    poll_policy(app).await || changed || moved || access_moved
}

async fn poll_policy(app: &mut App) -> bool {
    let document = app.view_mode == ViewMode::PolicyView;
    let Some(source) = app.iam_state.policy_source.clone().filter(|_| document) else {
        if app.iam_state.policy.take().is_some() {
            app.iam_state.policy_document.clear();
            return true;
        }
        return false;
    };
    let scope = policy_scope(app, &source);
    let mut changed = false;
    if !app
        .iam_state
        .policy
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        app.iam_state.policy_document.clear();
        app.iam_state.policy = Some(DetailRead::requested(scope.clone()));
        changed = true;
    }
    let config = app.aws.config.clone();
    let read = app.iam_state.policy.as_mut().expect("requested above");
    let (moved, arrived) = read
        .drive(&scope, "Policy read failed", move || async move {
            let read = IamClient::new(config);
            match tokio::time::timeout(TIMEOUT, read.policy_document(&source)).await {
                Ok(document) => document.map(Box::new),
                Err(_) => Err(format!(
                    "Policy read timed out after {}s",
                    TIMEOUT.as_secs()
                )),
            }
        })
        .await;
    if arrived {
        let state = &mut app.iam_state;
        state.policy_document = state
            .policy
            .as_ref()
            .and_then(DetailRead::detail)
            .cloned()
            .unwrap_or_default();
    }
    changed || moved
}

/// A Permissions row of `entity`, with where its document is.
fn policy_row(entity: &Entity, read: &PagePolicy) -> Policy {
    let mut row = match (&read.arn, &read.facts) {
        (Some(arn), Some(facts)) => rows::managed_policy(&read.name, arn, facts),
        _ => rows::inline_policy(read.name.clone()),
    };
    if let Some(group) = &read.via_group {
        row.attached_via = format!("Group {group}");
    }
    if read.arn.is_none() {
        let policy = read.name.clone();
        row.source = Some(match (&read.via_group, entity) {
            (Some(group), _) | (None, Entity::Group(group)) => PolicySource::GroupInline {
                group: group.clone(),
                policy,
            },
            (None, Entity::User(user)) => PolicySource::UserInline {
                user: user.clone(),
                policy,
            },
            (None, Entity::Role(role)) => PolicySource::RoleInline {
                role: role.clone(),
                policy,
            },
        });
    }
    row
}

/// The Access Advisor report of the page with `arn`.
async fn last_accessed(
    client: IamClient,
    arn: Option<String>,
) -> Result<Vec<LastAccessedService>, String> {
    let arn = arn.ok_or("The ARN of this page was not read")?;
    let services = client.last_accessed(&arn).await?;
    Ok(services.iter().map(rows::service_access).collect())
}

/// Every tab of the page of `entity` but Last accessed, read at once.
async fn read_tabs(client: IamClient, entity: Entity) -> Tabs {
    let client = &client;
    let policies = |read: Result<Vec<PagePolicy>, String>| {
        read.map(|policies| {
            policies
                .iter()
                .map(|policy| policy_row(&entity, policy))
                .collect()
        })
    };
    match &entity {
        Entity::User(name) => {
            let (permissions, groups, tags, credentials, summary) = tokio::join!(
                client.user_policies(name),
                client.user_memberships(name),
                client.list_user_tags(name),
                client.security_credentials(name),
                client.user_summary(name),
            );
            Tabs {
                permissions: Some(policies(permissions)),
                groups: Some(groups.map(|read| read.iter().map(rows::membership).collect())),
                tags: Some(tags),
                credentials: Some(credentials.iter().map(rows::credential).collect()),
                summary: Some(rows::user_summary(&summary)),
                ..Default::default()
            }
        }
        Entity::Role(name) => {
            let (permissions, summary, profiles, tags) = tokio::join!(
                client.role_policies(name),
                client.role_summary(name),
                client.instance_profiles_of_role(name),
                client.list_role_tags(name),
            );
            Tabs {
                permissions: Some(policies(permissions)),
                trust: Some(summary.clone().and_then(|read| read.trust)),
                summary: Some(rows::role_summary(&summary, &profiles)),
                tags: Some(tags),
                ..Default::default()
            }
        }
        Entity::Group(name) => {
            let members = async {
                let members = client.group_members(name).await?;
                let names: Vec<String> = members.iter().map(|m| m.name.clone()).collect();
                let credentials = client.member_credentials(&names).await;
                let now = chrono::Utc::now();
                Ok::<_, String>(
                    members
                        .iter()
                        .zip(&credentials)
                        .map(|(member, read)| rows::member(member, read, now))
                        .collect(),
                )
            };
            let (users, permissions) = tokio::join!(members, client.group_policies(name));
            Tabs {
                users: Some(users),
                permissions: Some(policies(permissions)),
                ..Default::default()
            }
        }
    }
}

/// Put each tab that was read where the page shows it.
fn fill(state: &mut crate::ui::iam::State) {
    let Some(tabs) = state.page.as_ref().and_then(DetailRead::detail) else {
        return;
    };
    if let Some(Ok(rows)) = &tabs.permissions {
        state.policies.items = rows.clone().into();
    }
    if let Some(Ok(rows)) = &tabs.groups {
        state.user_group_memberships.items = rows.clone().into();
    }
    if let Some(rows) = &tabs.credentials {
        state.user_credentials.items = rows.clone().into();
    }
    if let Some(Ok(rows)) = &tabs.users {
        state.group_users.items = rows.clone().into();
    }
    if let Some(Ok(document)) = &tabs.trust {
        state.trust_policy_document = document.clone();
    }
    if let Some(Ok(tags)) = &tabs.tags {
        state.tags.items = tags
            .iter()
            .map(|(key, value)| RoleTag {
                key: key.clone(),
                value: value.clone(),
            })
            .collect::<Vec<_>>()
            .into();
        state.user_tags.items = tags
            .iter()
            .map(|(key, value)| UserTag {
                key: key.clone(),
                value: value.clone(),
            })
            .collect::<Vec<_>>()
            .into();
    }
}

#[cfg(test)]
mod tests;
