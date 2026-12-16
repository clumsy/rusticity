use crate::app::{App, ViewMode};
use crate::column_filter;
use crate::common::{
    filter_by_field, render_pagination_text, CyclicEnum, InputFocus, SortDirection,
};
use crate::iam::page::Part;
use crate::iam::{
    GroupColumn, GroupUser, GroupUserColumn, IamGroup, IamRole, IamUser, LastAccessedService,
    LastAccessedServiceColumn, Policy, PolicyColumn, RoleColumn, RoleTag, SecurityCredential,
    SecurityCredentialColumn, UserColumn, UserGroup, UserGroupColumn, UserTag,
};
use crate::keymap::Mode;
use crate::table::TableState;
use crate::tags::{self, TagsConfig};
use crate::ui::filter::{render_simple_filter, SimpleFilterConfig};
use crate::ui::table::{expanded_from_columns, plain_expanded_content, Column, TableConfig};
use crate::ui::{
    block_height_for, calculate_dynamic_height, format_title, labeled_field,
    render_fields_with_dynamic_columns, render_last_accessed_section, render_permissions_section,
    render_search_filter, render_summary, render_tabs, render_tags_section, titled_block, vertical,
};
use ratatui::{prelude::*, widgets::*};

pub const POLICY_TYPE_DROPDOWN: InputFocus = InputFocus::Dropdown("PolicyType");
pub const HISTORY_FILTER: InputFocus = InputFocus::Dropdown("HistoryFilter");
pub const POLICY_FILTER_CONTROLS: [InputFocus; 3] = [
    InputFocus::Filter,
    POLICY_TYPE_DROPDOWN,
    InputFocus::Pagination,
];

pub const ROLE_FILTER_CONTROLS: [InputFocus; 2] = [InputFocus::Filter, InputFocus::Pagination];

pub const USER_SIMPLE_FILTER_CONTROLS: [InputFocus; 2] =
    [InputFocus::Filter, InputFocus::Pagination];

pub const USER_LAST_ACCESSED_FILTER_CONTROLS: [InputFocus; 3] =
    [InputFocus::Filter, HISTORY_FILTER, InputFocus::Pagination];

pub const GROUP_FILTER_CONTROLS: [InputFocus; 2] = [InputFocus::Filter, InputFocus::Pagination];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UserTab {
    Permissions,
    Groups,
    Tags,
    SecurityCredentials,
    LastAccessed,
}

impl CyclicEnum for UserTab {
    const ALL: &'static [Self] = &[
        Self::Permissions,
        Self::Groups,
        Self::Tags,
        Self::SecurityCredentials,
        Self::LastAccessed,
    ];
}

impl UserTab {
    pub fn name(&self) -> &'static str {
        match self {
            UserTab::Permissions => "Permissions",
            UserTab::Groups => "Groups",
            UserTab::Tags => "Tags",
            UserTab::SecurityCredentials => "Security credentials",
            UserTab::LastAccessed => "Last Accessed",
        }
    }
}

/// The tabs of a role page. Revoke sessions, a write in the console, is not
/// one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RoleTab {
    Permissions,
    TrustRelationships,
    Tags,
    LastAccessed,
}

impl CyclicEnum for RoleTab {
    const ALL: &'static [Self] = &[
        Self::Permissions,
        Self::TrustRelationships,
        Self::Tags,
        Self::LastAccessed,
    ];
}

impl RoleTab {
    pub fn name(&self) -> &'static str {
        match self {
            RoleTab::Permissions => "Permissions",
            RoleTab::TrustRelationships => "Trust relationships",
            RoleTab::Tags => "Tags",
            RoleTab::LastAccessed => "Last Accessed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GroupTab {
    Users,
    Permissions,
    AccessAdvisor,
}

impl CyclicEnum for GroupTab {
    const ALL: &'static [Self] = &[Self::Users, Self::Permissions, Self::AccessAdvisor];
}

impl GroupTab {
    pub fn name(&self) -> &'static str {
        match self {
            GroupTab::Users => "Users",
            GroupTab::Permissions => "Permissions",
            GroupTab::AccessAdvisor => "Access Advisor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AccessHistoryFilter {
    NoFilter,
    ServicesAccessed,
    ServicesNotAccessed,
}

impl CyclicEnum for AccessHistoryFilter {
    const ALL: &'static [Self] = &[
        Self::NoFilter,
        Self::ServicesAccessed,
        Self::ServicesNotAccessed,
    ];
}

impl AccessHistoryFilter {
    pub fn name(&self) -> &'static str {
        match self {
            AccessHistoryFilter::NoFilter => "No filter",
            AccessHistoryFilter::ServicesAccessed => "Services accessed",
            AccessHistoryFilter::ServicesNotAccessed => "Services not accessed",
        }
    }
}

pub struct State {
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub users_sort: crate::sort::Choice,
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub roles_sort: crate::sort::Choice,
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub groups_sort: crate::sort::Choice,
    /// The Users tab of an entered group; see `crate::sort::Choice`.
    pub group_users_sort: crate::sort::Choice,
    /// The Permissions policies of an entered user, role or group.
    pub policies_sort: crate::sort::Choice,
    /// The Tags of an entered role, Key ascending until chosen.
    pub role_tags_sort: crate::sort::SortOrder,
    /// The Tags of an entered user, Key ascending until chosen.
    pub user_tags_sort: crate::sort::SortOrder,
    /// The Groups tab of an entered user; see `crate::sort::Choice`.
    pub memberships_sort: crate::sort::Choice,
    /// The Security credentials tab of an entered user; see
    /// `crate::sort::Choice`.
    pub credentials_sort: crate::sort::Choice,
    /// The Last accessed (Access Advisor) tab; see `crate::sort::Choice`.
    pub last_accessed_sort: crate::sort::Choice,
    /// The read of the entered user, role or group page; see
    /// `crate::iam::page`.
    pub(crate) page: Option<crate::elb::DetailRead<crate::iam::page::Tabs>>,
    /// The Access Advisor read of the entered page, for Last accessed.
    pub(crate) access: Option<crate::elb::DetailRead<Vec<LastAccessedService>>>,
    /// The document read of the policy opened from Permissions, and where.
    pub(crate) policy: Option<crate::elb::DetailRead<String>>,
    pub(crate) policy_source: Option<rusticity_core::iam::page::PolicySource>,
    pub users: TableState<IamUser>,
    pub current_user: Option<String>,
    pub user_tab: UserTab,
    pub user_input_focus: InputFocus,
    pub roles: TableState<IamRole>,
    pub current_role: Option<String>,
    pub role_tab: RoleTab,
    pub role_input_focus: InputFocus,
    pub groups: TableState<IamGroup>,
    pub current_group: Option<String>,
    pub group_tab: GroupTab,
    pub group_input_focus: InputFocus,
    pub policies: TableState<Policy>,
    pub policy_type_filter: String,
    pub policy_input_focus: InputFocus,
    pub current_policy: Option<String>,
    pub policy_document: String,
    pub policy_scroll: usize,
    pub trust_policy_document: String,
    pub trust_policy_scroll: usize,
    pub tags: TableState<RoleTag>,
    pub user_tags: TableState<UserTag>,
    pub user_group_memberships: TableState<UserGroup>,
    pub user_credentials: TableState<SecurityCredential>,
    pub group_users: TableState<GroupUser>,
    pub last_accessed_services: TableState<LastAccessedService>,
    pub last_accessed_filter: String,
    pub last_accessed_history_filter: AccessHistoryFilter,
    pub last_accessed_input_focus: InputFocus,
    /// The tab-owned list reads; an entered user, role or group reads its
    /// page instead (`page`).
    pub(crate) users_inventory: crate::inventory_read::OwnedInventory<IamUser>,
    pub(crate) roles_inventory: crate::inventory_read::OwnedInventory<IamRole>,
    pub(crate) groups_inventory: crate::inventory_read::OwnedInventory<IamGroup>,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> Self {
        Self {
            users_sort: Default::default(),
            roles_sort: Default::default(),
            groups_sort: Default::default(),
            group_users_sort: Default::default(),
            policies_sort: Default::default(),
            role_tags_sort: crate::tags::default_sort(),
            user_tags_sort: crate::tags::default_sort(),
            memberships_sort: Default::default(),
            credentials_sort: Default::default(),
            last_accessed_sort: Default::default(),
            page: None,
            access: None,
            policy: None,
            policy_source: None,
            users: TableState::new(),
            current_user: None,
            user_tab: UserTab::Permissions,
            user_input_focus: InputFocus::Filter,
            roles: TableState::new(),
            current_role: None,
            role_tab: RoleTab::Permissions,
            role_input_focus: InputFocus::Filter,
            groups: TableState::new(),
            current_group: None,
            group_tab: GroupTab::Users,
            group_input_focus: InputFocus::Filter,
            policies: TableState::new(),
            policy_type_filter: "All types".to_string(),
            policy_input_focus: InputFocus::Filter,
            current_policy: None,
            policy_document: String::new(),
            policy_scroll: 0,
            trust_policy_document: String::new(),
            trust_policy_scroll: 0,
            tags: TableState::new(),
            user_tags: TableState::new(),
            user_group_memberships: TableState::new(),
            user_credentials: TableState::new(),
            group_users: TableState::new(),
            last_accessed_services: TableState::new(),
            last_accessed_filter: String::new(),
            last_accessed_history_filter: AccessHistoryFilter::NoFilter,
            last_accessed_input_focus: InputFocus::Filter,
            users_inventory: Default::default(),
            roles_inventory: Default::default(),
            groups_inventory: Default::default(),
        }
    }

    /// The status of the level on screen: the policy document opened from a
    /// page, else the entered page (still loading while its Access Advisor
    /// read runs), else the list of `service`, one of the three IAM lists.
    pub(crate) fn load_status(
        &self,
        service: crate::app::Service,
    ) -> crate::async_read::ReadStatus {
        use crate::app::Service;
        use crate::async_read::ReadStatus;
        let entered = match service {
            Service::IamUsers => self.current_user.is_some(),
            Service::IamRoles => self.current_role.is_some(),
            Service::IamUserGroups => self.current_group.is_some(),
            _ => false,
        };
        if entered {
            if let Some(policy) = &self.policy {
                return policy.status();
            }
            let page = self
                .page
                .as_ref()
                .map_or(ReadStatus::Idle, |read| read.status());
            return match self.access.as_ref().map(|read| read.status()) {
                Some(access @ ReadStatus::Loading { .. }) if page.is_ready() => access,
                _ => page,
            };
        }
        match service {
            Service::IamUsers => self.users_inventory.status(&self.users),
            Service::IamRoles => self.roles_inventory.status(&self.roles),
            Service::IamUserGroups => self.groups_inventory.status(&self.groups),
            _ => crate::async_read::ReadStatus::Idle,
        }
    }
}

pub fn render_users(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    if app.iam_state.current_user.is_none() {
        render_user_list(frame, app, area);
    } else if app.view_mode == ViewMode::PolicyView {
        render_policy_view(frame, app, area);
    } else {
        render_user_detail(frame, app, area);
    }
}

pub fn render_user_list(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = vertical(
        [
            Constraint::Length(3), // Filter
            Constraint::Min(0),    // Table
        ],
        area,
    );

    // Filter
    let filtered_users = filtered_iam_users(app);
    let filtered_count = filtered_users.len();
    let page_size = app.iam_state.users.page_size.value();
    render_search_filter(
        frame,
        chunks[0],
        &app.iam_state.users.filter,
        app.mode == Mode::FilterInput,
        app.iam_state.users.selected,
        filtered_count,
        page_size,
    );

    // Table
    let scroll_offset = app.iam_state.users.scroll_offset;
    let page_users: Vec<_> = filtered_users
        .iter()
        .skip(scroll_offset)
        .take(page_size)
        .collect();

    let columns: Vec<Box<dyn Column<&IamUser>>> = app
        .iam_user_visible_column_ids
        .iter()
        .filter_map(|col_id| {
            UserColumn::from_id(col_id).map(|col| Box::new(col) as Box<dyn Column<&IamUser>>)
        })
        .collect();

    let expanded_index = app.iam_state.users.expanded_item.and_then(|idx| {
        if idx >= scroll_offset && idx < scroll_offset + page_size {
            Some(idx - scroll_offset)
        } else {
            None
        }
    });

    let config = TableConfig {
        items: page_users,
        selected_index: app.iam_state.users.selected - app.iam_state.users.scroll_offset,
        expanded_index,
        columns: &columns,
        sort_column: &user_sort_header(app).0,
        sort_direction: user_sort_header(app).1,
        title: format_title(&crate::ui::title::count(
            "Users",
            filtered_count,
            app.iam_state.users.items.len(),
            false,
        )),
        area: chunks[1],
        get_expanded_content: Some(Box::new(|user: &&IamUser| {
            expanded_from_columns(&columns, user)
        })),
        column_scroll: Some(&app.column_scroll),
        matches: column_filter::marks::<&IamUser, _>(
            &app.iam_state.users.filter,
            UserColumn::all(),
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != Mode::FilterInput,
    };

    // The list read owns the rows, as in every other list.
    crate::ui::loading::render_table(
        frame,
        config,
        app.iam_state.load_status(crate::app::Service::IamUsers),
        "Users",
        crate::iam::inventory::error(app, crate::app::Service::IamUsers),
        crate::ui::loading::EmptyState {
            no_items: "No users in this account.",
            has_unfiltered_items: !app.iam_state.users.items.is_empty(),
        },
    );
}

pub fn render_roles(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    if app.iam_state.current_role.is_none() {
        render_role_list(frame, app, area);
    } else if app.view_mode == ViewMode::PolicyView {
        render_policy_view(frame, app, area);
    } else {
        render_role_detail(frame, app, area);
    }
}

pub fn render_user_groups(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    if app.iam_state.current_group.is_none() {
        render_group_list(frame, app, area);
    } else if app.view_mode == ViewMode::PolicyView {
        render_policy_view(frame, app, area);
    } else {
        render_group_detail(frame, app, area);
    }
}

pub fn render_group_detail(frame: &mut Frame, app: &App, area: Rect) {
    // Calculate summary height
    let summary_height = if app.iam_state.current_group.is_some() {
        block_height_for(3) // 3 fields
    } else {
        0
    };

    let chunks = vertical(
        [
            Constraint::Length(summary_height), // Summary
            Constraint::Length(1),              // Tabs
            Constraint::Min(0),                 // Content
        ],
        area,
    );

    if let Some(group_name) = &app.iam_state.current_group {
        // Summary section
        if let Some(group) = app
            .iam_state
            .groups
            .items
            .iter()
            .find(|g| g.group_name == *group_name)
        {
            render_summary(
                frame,
                chunks[0],
                " Summary ",
                &[
                    ("User group name: ", group.group_name.clone()),
                    ("Creation time: ", group.creation_time.clone()),
                    ("ARN: ", group.arn.clone()),
                ],
            );
        }

        // Tabs
        let tabs: Vec<(&str, GroupTab)> =
            GroupTab::ALL.iter().map(|tab| (tab.name(), *tab)).collect();
        render_tabs(frame, chunks[1], &tabs, &app.iam_state.group_tab);

        // Content area based on selected tab
        match app.iam_state.group_tab {
            GroupTab::Users => {
                render_group_users_tab(frame, app, chunks[2]);
            }
            GroupTab::Permissions => {
                render_permissions_section(
                    frame,
                    chunks[2],
                    "You can attach up to 10 managed policies.",
                    |f, area| render_policies_table(f, app, area),
                );
            }
            GroupTab::AccessAdvisor => {
                render_group_access_advisor_tab(frame, app, chunks[2]);
            }
        }
    }
}

pub fn render_group_users_tab(frame: &mut Frame, app: &App, area: Rect) {
    render_group_users_table(frame, app, area);
}

pub fn render_group_users_table(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = vertical(
        [
            Constraint::Length(3), // Filter with pagination
            Constraint::Min(0),    // Table
        ],
        area,
    );

    let page_size = app.iam_state.group_users.page_size.value();
    let filtered_users = filtered_group_users(app);

    let filtered_count = filtered_users.len();
    let total_pages = filtered_count.div_ceil(page_size);
    let current_page = app.iam_state.group_users.selected / page_size;
    let pagination = render_pagination_text(current_page, total_pages);

    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.iam_state.group_users.filter,
            placeholder: "Search",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: true,
            is_pagination_focused: false,
        },
    );

    let scroll_offset = app.iam_state.group_users.scroll_offset;
    let page_users: Vec<&GroupUser> = filtered_users
        .into_iter()
        .skip(scroll_offset)
        .take(page_size)
        .collect();

    let columns: Vec<Box<dyn Column<GroupUser>>> = GroupUserColumn::ALL
        .into_iter()
        .map(|column| Box::new(column) as Box<dyn Column<GroupUser>>)
        .collect();
    let (sort_column, sort_direction) = group_user_sort_header(app);

    let expanded_index = app.iam_state.group_users.expanded_item.and_then(|idx| {
        if idx >= scroll_offset && idx < scroll_offset + page_size {
            Some(idx - scroll_offset)
        } else {
            None
        }
    });

    let config = TableConfig {
        items: page_users,
        selected_index: app.iam_state.group_users.selected - scroll_offset,
        expanded_index,
        columns: &columns,
        sort_column: &sort_column,
        sort_direction,
        title: format_title(&format!(
            "Users ({})",
            app.iam_state.group_users.items.len()
        )),
        area: chunks[1],
        column_scroll: Some(&app.column_scroll),
        matches: column_filter::marks::<GroupUser, _>(
            &app.iam_state.group_users.filter,
            GroupUserColumn::ALL,
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != Mode::ColumnSelector,
        get_expanded_content: Some(Box::new(|user: &GroupUser| {
            plain_expanded_content(format!(
                "User name: {}\nGroups: {}\nLast activity: {}\nCreation time: {}",
                user.user_name, user.groups, user.last_activity, user.creation_time
            ))
        })),
    };

    render_page_table(
        frame,
        app,
        config,
        Part::Users,
        "No users in this group.",
        !app.iam_state.group_users.items.is_empty(),
    );
}

/// A table of the entered page: its tab read owns the rows.
fn render_page_table<T>(
    frame: &mut Frame,
    app: &App,
    config: TableConfig<T>,
    part: Part,
    no_items: &str,
    has_unfiltered_items: bool,
) {
    let (status, error) = crate::iam::page::part(app, part);
    crate::ui::loading::render_table(
        frame,
        config,
        status,
        "rows",
        error,
        crate::ui::loading::EmptyState {
            no_items,
            has_unfiltered_items,
        },
    );
}

pub fn render_group_access_advisor_tab(frame: &mut Frame, app: &App, area: Rect) {
    render_last_accessed_table(frame, app, area);
}

pub fn render_group_list(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = vertical(
        [
            Constraint::Length(3), // Filter
            Constraint::Min(0),    // Table
        ],
        area,
    );

    let page_size = app.iam_state.groups.page_size.value();
    let filtered_groups = filtered_iam_groups(app);

    let filtered_count = filtered_groups.len();
    let total_pages = filtered_count.div_ceil(page_size);
    let current_page = app.iam_state.groups.selected / page_size;
    let pagination = render_pagination_text(current_page, total_pages);

    use crate::ui::filter::{render_simple_filter, SimpleFilterConfig};
    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.iam_state.groups.filter,
            placeholder: "Search",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.iam_state.group_input_focus == InputFocus::Filter,
            is_pagination_focused: app.iam_state.group_input_focus == InputFocus::Pagination,
        },
    );

    let scroll_offset = app.iam_state.groups.scroll_offset;
    let page_groups: Vec<&IamGroup> = filtered_groups
        .into_iter()
        .skip(scroll_offset)
        .take(page_size)
        .collect();

    let columns: Vec<Box<dyn Column<IamGroup>>> = app
        .iam_group_visible_column_ids
        .iter()
        .filter_map(|name| GroupColumn::from_name(name))
        .map(|column| Box::new(column) as Box<dyn Column<IamGroup>>)
        .collect();
    let (sort_column, sort_direction) = group_sort_header(app);

    let expanded_index = app.iam_state.groups.expanded_item.and_then(|idx| {
        if idx >= scroll_offset && idx < scroll_offset + page_size {
            Some(idx - scroll_offset)
        } else {
            None
        }
    });

    let config = TableConfig {
        items: page_groups,
        selected_index: app.iam_state.groups.selected - scroll_offset,
        expanded_index,
        columns: &columns,
        sort_column: &sort_column,
        sort_direction,
        title: format_title(&format!(
            "User groups ({})",
            app.iam_state.groups.items.len()
        )),
        area: chunks[1],
        column_scroll: Some(&app.column_scroll),
        matches: column_filter::marks::<IamGroup, _>(
            &app.iam_state.groups.filter,
            GroupColumn::all(),
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != Mode::ColumnSelector,
        get_expanded_content: Some(Box::new(|group: &IamGroup| {
            expanded_from_columns(&columns, group)
        })),
    };

    // The list read owns the rows, as in every other list.
    crate::ui::loading::render_table(
        frame,
        config,
        app.iam_state
            .load_status(crate::app::Service::IamUserGroups),
        "User groups",
        crate::iam::inventory::error(app, crate::app::Service::IamUserGroups),
        crate::ui::loading::EmptyState {
            no_items: "No user groups in this account.",
            has_unfiltered_items: !app.iam_state.groups.items.is_empty(),
        },
    );
}

pub fn render_role_list(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = vertical(
        [
            Constraint::Length(3), // Filter
            Constraint::Min(0),    // Table
        ],
        area,
    );

    // Filter with CFN pattern
    let page_size = app.iam_state.roles.page_size.value();
    let filtered_count = filtered_iam_roles(app).len();
    let total_pages = if filtered_count == 0 {
        1
    } else {
        filtered_count.div_ceil(page_size)
    };
    let current_page = if filtered_count == 0 {
        0
    } else {
        app.iam_state.roles.selected / page_size
    };
    let pagination = render_pagination_text(current_page, total_pages);

    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.iam_state.roles.filter,
            placeholder: "Search",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.iam_state.role_input_focus == InputFocus::Filter,
            is_pagination_focused: app.iam_state.role_input_focus == InputFocus::Pagination,
        },
    );

    // Table
    let scroll_offset = app.iam_state.roles.scroll_offset;
    let page_roles: Vec<_> = filtered_iam_roles(app)
        .into_iter()
        .skip(scroll_offset)
        .take(page_size)
        .collect();

    let mut columns: Vec<Box<dyn Column<IamRole>>> = vec![];
    for col_id in &app.iam_role_visible_column_ids {
        if let Some(col) = RoleColumn::from_id(col_id) {
            columns.push(Box::new(col));
        }
    }

    let expanded_index = app.iam_state.roles.expanded_item.and_then(|idx| {
        if idx >= scroll_offset && idx < scroll_offset + page_size {
            Some(idx - scroll_offset)
        } else {
            None
        }
    });

    let config = TableConfig {
        items: page_roles,
        selected_index: app.iam_state.roles.selected % page_size,
        expanded_index,
        columns: &columns,
        sort_column: &role_sort_header(app).0,
        sort_direction: role_sort_header(app).1,
        title: format_title(&crate::ui::title::count(
            "Roles",
            filtered_count,
            app.iam_state.roles.items.len(),
            false,
        )),
        area: chunks[1],
        column_scroll: Some(&app.column_scroll),
        matches: column_filter::marks::<IamRole, _>(&app.iam_state.roles.filter, RoleColumn::all()),
        row_scroll: &app.row_scroll,
        is_active: app.mode != Mode::ColumnSelector,
        get_expanded_content: Some(Box::new(|role: &IamRole| {
            expanded_from_columns(&columns, role)
        })),
    };

    // The list read owns the rows, as in every other list.
    crate::ui::loading::render_table(
        frame,
        config,
        app.iam_state.load_status(crate::app::Service::IamRoles),
        "Roles",
        crate::iam::inventory::error(app, crate::app::Service::IamRoles),
        crate::ui::loading::EmptyState {
            no_items: "No roles in this account.",
            has_unfiltered_items: !app.iam_state.roles.items.is_empty(),
        },
    );
}

pub fn render_role_detail(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    // Calculate summary height
    let summary_height = if app.iam_state.current_role.is_some() {
        block_height_for(5 + crate::iam::page::summary_fields(app).len() + 1) // 5 fields, the page read's, the link
    } else {
        0
    };

    let chunks = vertical(
        [
            Constraint::Length(summary_height), // Summary
            Constraint::Length(1),              // Tabs
            Constraint::Min(0),                 // Content
        ],
        area,
    );

    // Summary section
    if let Some(role_name) = &app.iam_state.current_role {
        if let Some(role) = app
            .iam_state
            .roles
            .items
            .iter()
            .find(|r| r.role_name == *role_name)
        {
            let formatted_duration =
                crate::ui::duration::seconds(role.max_session_duration.map(i64::from));

            let mut fields = vec![
                ("ARN: ".to_string(), role.arn.clone()),
                (
                    "Trusted entities: ".to_string(),
                    role.trusted_entities.clone(),
                ),
                ("Max session duration: ".to_string(), formatted_duration),
                ("Created: ".to_string(), role.creation_time.clone()),
                ("Description: ".to_string(), role.description.clone()),
            ];
            fields.extend(
                crate::iam::page::summary_fields(app)
                    .into_iter()
                    .map(|(label, value)| (format!("{label}: "), value)),
            );
            fields.push((
                "Link to switch roles: ".to_string(),
                crate::iam::rows::switch_role_link(&role.arn),
            ));
            let fields: Vec<(&str, String)> = fields
                .iter()
                .map(|(l, v)| (l.as_str(), v.clone()))
                .collect();
            render_summary(frame, chunks[0], " Summary ", &fields);
        }
    }

    // Tabs
    render_tabs(
        frame,
        chunks[1],
        &RoleTab::ALL
            .iter()
            .map(|tab| (tab.name(), *tab))
            .collect::<Vec<_>>(),
        &app.iam_state.role_tab,
    );

    // Content based on selected tab
    match app.iam_state.role_tab {
        RoleTab::Permissions => {
            render_permissions_section(
                frame,
                chunks[2],
                "You can attach up to 10 managed policies.",
                |f, area| render_policies_table(f, app, area),
            );
        }
        RoleTab::TrustRelationships => {
            // GetRole owns the document: nothing shows until it is read.
            let (status, error) = crate::iam::page::part(app, Part::Trust);
            if !crate::ui::loading::render(frame, chunks[2], status, "trust policy", error) {
                crate::text_viewer::render(
                    frame,
                    app,
                    chunks[2],
                    &app.iam_state.trust_policy_document,
                    app.iam_state.trust_policy_scroll,
                    "Trust Policy",
                    true,
                    crate::ui::Highlight::Json,
                );
            }
        }
        RoleTab::Tags => {
            render_tags_section(frame, chunks[2], |f, area| render_tags_table(f, app, area));
        }
        RoleTab::LastAccessed => {
            render_last_accessed_section(
                frame,
                chunks[2],
                "Last accessed information shows the services that this role can access and when those services were last accessed. Review this data to remove unused permissions.",
                "IAM reports activity for services and management actions. Learn more about action last accessed information. To see actions, choose the appropriate service name from the list.",
                |f, area| render_last_accessed_table(f, app, area),
            );
        }
    }
}

pub fn render_user_detail(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    // Build summary lines first to calculate height
    let summary_lines = if let Some(user_name) = &app.iam_state.current_user {
        if let Some(user) = app
            .iam_state
            .users
            .items
            .iter()
            .find(|u| u.user_name == *user_name)
        {
            let mut lines = vec![
                labeled_field("ARN", &user.arn),
                labeled_field("Console access", &user.console_access),
                labeled_field("Access key", &user.access_key_id),
                labeled_field("Created", &user.creation_time),
                labeled_field("Last console sign-in", &user.console_last_sign_in),
            ];
            lines.extend(
                crate::iam::page::summary_fields(app)
                    .iter()
                    .map(|(label, value)| labeled_field(label, value)),
            );
            lines
        } else {
            vec![]
        }
    } else {
        vec![]
    };

    // Calculate summary height
    let summary_height = if summary_lines.is_empty() {
        0
    } else {
        calculate_dynamic_height(&summary_lines, area.width.saturating_sub(4)) + 2
    };

    let chunks = vertical(
        [
            Constraint::Length(summary_height), // Summary
            Constraint::Length(1),              // Tabs
            Constraint::Min(0),                 // Content
        ],
        area,
    );

    // Summary section
    if !summary_lines.is_empty() {
        let summary_block = titled_block("Summary");

        let summary_inner = summary_block.inner(chunks[0]);
        frame.render_widget(summary_block, chunks[0]);

        render_fields_with_dynamic_columns(frame, summary_inner, summary_lines);
    }

    // Tabs
    render_tabs(
        frame,
        chunks[1],
        &UserTab::ALL
            .iter()
            .map(|tab| (tab.name(), *tab))
            .collect::<Vec<_>>(),
        &app.iam_state.user_tab,
    );

    // Content area - Permissions tab
    if app.iam_state.user_tab == UserTab::Permissions {
        render_permissions_tab(frame, app, chunks[2]);
    } else if app.iam_state.user_tab == UserTab::Groups {
        render_user_groups_tab(frame, app, chunks[2]);
    } else if app.iam_state.user_tab == UserTab::Tags {
        render_tags_section(frame, chunks[2], |f, area| {
            render_user_tags_table(f, app, area)
        });
    } else if app.iam_state.user_tab == UserTab::SecurityCredentials {
        render_user_credentials_table(frame, app, chunks[2]);
    } else if app.iam_state.user_tab == UserTab::LastAccessed {
        render_user_last_accessed_tab(frame, app, chunks[2]);
    }
}

pub fn render_permissions_tab(frame: &mut Frame, app: &App, area: Rect) {
    render_permissions_section(
        frame,
        area,
        "Permissions are defined by policies attached to the user directly or through groups.",
        |f, area| render_policies_table(f, app, area),
    );
}

pub fn render_policy_view(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    // The document read owns the pane: nothing older shows while it reads.
    let (status, error) = crate::iam::page::policy_status(app);
    if crate::ui::loading::render(frame, area, status, "policy", error) {
        return;
    }
    crate::text_viewer::render(
        frame,
        app,
        area,
        &app.iam_state.policy_document,
        app.iam_state.policy_scroll,
        " Policy Document ",
        true,
        crate::ui::Highlight::Json,
    );
}

pub fn render_policies_table(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = vertical(
        [
            Constraint::Length(3), // Filter bar
            Constraint::Min(0),    // Table
        ],
        area,
    );

    // The rows the keys move over, in the same order.
    let page_size = app.iam_state.policies.page_size.value();
    let filtered_policies = filtered_iam_policies(app);

    let filtered_count = filtered_policies.len();
    let total_pages = filtered_count.div_ceil(page_size);
    let current_page = app.iam_state.policies.selected / page_size;
    let pagination = render_pagination_text(current_page, total_pages);
    let policy_type_text = format!("Type: {}", app.iam_state.policy_type_filter);

    use crate::ui::filter::{render_filter_bar, FilterConfig, FilterControl};
    render_filter_bar(
        frame,
        FilterConfig {
            filter_text: &app.iam_state.policies.filter,
            placeholder: "Search",
            mode: app.mode,
            is_input_focused: app.iam_state.policy_input_focus == InputFocus::Filter,
            controls: vec![
                FilterControl {
                    text: policy_type_text,
                    is_focused: app.iam_state.policy_input_focus == POLICY_TYPE_DROPDOWN,
                },
                FilterControl {
                    text: pagination.clone(),
                    is_focused: app.iam_state.policy_input_focus == InputFocus::Pagination,
                },
            ],
            area: chunks[0],
        },
    );

    // Table
    let scroll_offset = app.iam_state.policies.scroll_offset;
    let page_policies: Vec<&Policy> = filtered_policies
        .into_iter()
        .skip(scroll_offset)
        .take(page_size)
        .collect();

    let columns: Vec<Box<dyn Column<Policy>>> = app
        .iam_policy_visible_column_ids
        .iter()
        .filter_map(|name| PolicyColumn::from_name(name))
        .map(|column| Box::new(column) as Box<dyn Column<Policy>>)
        .collect();
    let (sort_column, sort_direction) = policy_sort_header(app);

    let expanded_index = app.iam_state.policies.expanded_item.and_then(|idx| {
        if idx >= scroll_offset && idx < scroll_offset + page_size {
            Some(idx - scroll_offset)
        } else {
            None
        }
    });

    let config = TableConfig {
        items: page_policies,
        selected_index: app.iam_state.policies.selected - scroll_offset,
        expanded_index,
        columns: &columns,
        sort_column: &sort_column,
        sort_direction,
        title: format_title(&crate::ui::title::count(
            "Permissions policies",
            filtered_count,
            app.iam_state.policies.items.len(),
            false,
        )),
        area: chunks[1],
        column_scroll: Some(&app.column_scroll),
        matches: column_filter::marks::<Policy, _>(
            &app.iam_state.policies.filter,
            PolicyColumn::ALL,
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != Mode::ColumnSelector,
        get_expanded_content: Some(Box::new(|policy: &Policy| {
            expanded_from_columns(&columns, policy)
        })),
    };

    render_page_table(
        frame,
        app,
        config,
        Part::Permissions,
        "No permissions policies.",
        !app.iam_state.policies.items.is_empty(),
    );

    // Render dropdown for policy type when focused (after table so it appears on top)
    if app.mode == Mode::FilterInput && app.iam_state.policy_input_focus == POLICY_TYPE_DROPDOWN {
        use crate::common::render_dropdown;
        let policy_types = ["All types", "AWS managed", "Customer managed"];
        let selected_idx = policy_types
            .iter()
            .position(|&t| t == app.iam_state.policy_type_filter)
            .unwrap_or(0);
        let controls_after = pagination.len() as u16 + 3;
        render_dropdown(
            frame,
            &policy_types,
            selected_idx,
            chunks[0],
            controls_after,
        );
    }
}

pub fn render_tags_table(frame: &mut Frame, app: &App, area: Rect) {
    tags::render(
        frame,
        area,
        TagsConfig {
            table: &app.iam_state.tags,
            items: &app.iam_state.tags.items,
            columns: vec![
                Box::new(crate::iam::TagColumn::Key),
                Box::new(crate::iam::TagColumn::Value),
            ],
            sort: tags::sort_of(app.iam_state.role_tags_sort).0,
            direction: tags::sort_of(app.iam_state.role_tags_sort).1,
            window: crate::table::TableWindow::ScrollOffset,
            focus: app.iam_state.role_input_focus,
            mode: app.mode,
            row_scroll: &app.row_scroll,
            loading: false,
            read: Some(crate::iam::page::part(app, Part::Tags)),
        },
    );
}

pub fn render_user_groups_tab(frame: &mut Frame, app: &App, area: Rect) {
    render_user_groups_table(frame, app, area);
}

pub fn render_user_groups_table(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = vertical(
        [
            Constraint::Length(3), // Filter with pagination
            Constraint::Min(0),    // Table
        ],
        area,
    );

    let page_size = app.iam_state.user_group_memberships.page_size.value();
    let filtered_groups = filtered_memberships(app);

    let filtered_count = filtered_groups.len();
    let total_pages = filtered_count.div_ceil(page_size);
    let current_page = app.iam_state.user_group_memberships.selected / page_size;
    let pagination = render_pagination_text(current_page, total_pages);

    use crate::ui::filter::{render_simple_filter, SimpleFilterConfig};
    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.iam_state.user_group_memberships.filter,
            placeholder: "Search",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.iam_state.user_input_focus == InputFocus::Filter,
            is_pagination_focused: app.iam_state.user_input_focus == InputFocus::Pagination,
        },
    );

    let scroll_offset = app.iam_state.user_group_memberships.scroll_offset;
    let page_groups: Vec<&UserGroup> = filtered_groups
        .into_iter()
        .skip(scroll_offset)
        .take(page_size)
        .collect();

    let columns: Vec<Box<dyn Column<UserGroup>>> = UserGroupColumn::ALL
        .into_iter()
        .map(|column| Box::new(column) as Box<dyn Column<UserGroup>>)
        .collect();
    let (sort_column, sort_direction) = membership_sort_header(app);

    let expanded_index = app
        .iam_state
        .user_group_memberships
        .expanded_item
        .and_then(|idx| {
            if idx >= scroll_offset && idx < scroll_offset + page_size {
                Some(idx - scroll_offset)
            } else {
                None
            }
        });

    let config = TableConfig {
        items: page_groups,
        selected_index: app.iam_state.user_group_memberships.selected - scroll_offset,
        expanded_index,
        columns: &columns,
        sort_column: &sort_column,
        sort_direction,
        title: format_title(&format!(
            "User groups membership ({})",
            app.iam_state.user_group_memberships.items.len()
        )),
        area: chunks[1],
        column_scroll: Some(&app.column_scroll),
        matches: column_filter::marks::<UserGroup, _>(
            &app.iam_state.user_group_memberships.filter,
            UserGroupColumn::ALL,
        ),
        row_scroll: &app.row_scroll,
        is_active: true,
        get_expanded_content: Some(Box::new(|group: &UserGroup| {
            plain_expanded_content(format!(
                "Group: {}\nAttached policies: {}",
                group.group_name, group.attached_policies
            ))
        })),
    };

    render_page_table(
        frame,
        app,
        config,
        Part::Groups,
        "This user is not in any group.",
        !app.iam_state.user_group_memberships.items.is_empty(),
    );
}

pub fn render_user_credentials_table(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = vertical([Constraint::Length(3), Constraint::Min(0)], area);
    let table = &app.iam_state.user_credentials;
    let page_size = table.page_size.value();
    let filtered = filtered_credentials(app);
    let total_pages = filtered.len().div_ceil(page_size);
    let pagination = render_pagination_text(table.selected / page_size, total_pages);
    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &table.filter,
            placeholder: "Search",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.iam_state.user_input_focus == InputFocus::Filter,
            is_pagination_focused: app.iam_state.user_input_focus == InputFocus::Pagination,
        },
    );
    let scroll_offset = table.scroll_offset;
    let page_rows: Vec<&SecurityCredential> = filtered
        .into_iter()
        .skip(scroll_offset)
        .take(page_size)
        .collect();
    let columns: Vec<Box<dyn Column<SecurityCredential>>> = SecurityCredentialColumn::ALL
        .into_iter()
        .map(|column| Box::new(column) as Box<dyn Column<SecurityCredential>>)
        .collect();
    let (sort_column, sort_direction) = credential_sort_header(app);
    let expanded_index = table.expanded_item.and_then(|idx| {
        (idx >= scroll_offset && idx < scroll_offset + page_size).then(|| idx - scroll_offset)
    });
    let config = TableConfig {
        items: page_rows,
        selected_index: table.selected - scroll_offset,
        expanded_index,
        columns: &columns,
        sort_column: &sort_column,
        sort_direction,
        title: format_title(&crate::ui::title::count(
            "Security credentials",
            table.items.len(),
            table.items.len(),
            false,
        )),
        area: chunks[1],
        column_scroll: Some(&app.column_scroll),
        matches: column_filter::marks::<SecurityCredential, _>(
            &table.filter,
            SecurityCredentialColumn::ALL,
        ),
        row_scroll: &app.row_scroll,
        is_active: true,
        get_expanded_content: Some(Box::new(|row: &SecurityCredential| {
            plain_expanded_content(
                SecurityCredentialColumn::ALL
                    .iter()
                    .map(|column| format!("{}: {}", column.name(), Column::render(column, row).0))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        })),
    };
    render_page_table(
        frame,
        app,
        config,
        Part::Credentials,
        "This user has no security credentials.",
        !table.items.is_empty(),
    );
}

pub fn render_user_last_accessed_tab(frame: &mut Frame, app: &App, area: Rect) {
    render_last_accessed_table(frame, app, area);
}

pub fn render_user_tags_table(frame: &mut Frame, app: &App, area: Rect) {
    tags::render(
        frame,
        area,
        TagsConfig {
            table: &app.iam_state.user_tags,
            items: &app.iam_state.user_tags.items,
            columns: vec![
                Box::new(crate::iam::TagColumn::Key),
                Box::new(crate::iam::TagColumn::Value),
            ],
            sort: tags::sort_of(app.iam_state.user_tags_sort).0,
            direction: tags::sort_of(app.iam_state.user_tags_sort).1,
            window: crate::table::TableWindow::ScrollOffset,
            focus: app.iam_state.user_input_focus,
            mode: app.mode,
            row_scroll: &app.row_scroll,
            loading: false,
            read: Some(crate::iam::page::part(app, Part::Tags)),
        },
    );
}

pub fn render_last_accessed_table(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = vertical(
        [
            Constraint::Length(3), // Filter bar
            Constraint::Min(0),    // Table
        ],
        area,
    );

    let page_size = app.iam_state.last_accessed_services.page_size.value();
    let filtered_services = filtered_last_accessed(app);

    let filtered_count = filtered_services.len();
    let total_pages = filtered_count.div_ceil(page_size);
    let current_page = app.iam_state.last_accessed_services.selected / page_size;
    let pagination = render_pagination_text(current_page, total_pages);

    let history_filter_text = format!(
        "Filter by access history: {}",
        app.iam_state.last_accessed_history_filter.name()
    );

    use crate::ui::filter::{render_filter_bar, FilterConfig, FilterControl};
    render_filter_bar(
        frame,
        FilterConfig {
            filter_text: &app.iam_state.last_accessed_filter,
            placeholder: "Search",
            mode: app.mode,
            is_input_focused: app.iam_state.last_accessed_input_focus == InputFocus::Filter,
            controls: vec![
                FilterControl {
                    text: history_filter_text,
                    is_focused: app.iam_state.last_accessed_input_focus == HISTORY_FILTER,
                },
                FilterControl {
                    text: pagination.clone(),
                    is_focused: app.iam_state.last_accessed_input_focus == InputFocus::Pagination,
                },
            ],
            area: chunks[0],
        },
    );

    // Table using common render_table
    let scroll_offset = app.iam_state.last_accessed_services.scroll_offset;
    let page_services: Vec<&LastAccessedService> = filtered_services
        .into_iter()
        .skip(scroll_offset)
        .take(page_size)
        .collect();

    let columns: Vec<Box<dyn Column<LastAccessedService>>> = LastAccessedServiceColumn::ALL
        .into_iter()
        .map(|column| Box::new(column) as Box<dyn Column<LastAccessedService>>)
        .collect();
    let (sort_column, sort_direction) = last_accessed_sort_header(app);

    let expanded_index = app
        .iam_state
        .last_accessed_services
        .expanded_item
        .and_then(|idx| {
            if idx >= scroll_offset && idx < scroll_offset + page_size {
                Some(idx - scroll_offset)
            } else {
                None
            }
        });

    let config = TableConfig {
        items: page_services,
        selected_index: app
            .iam_state
            .last_accessed_services
            .selected
            .saturating_sub(scroll_offset),
        expanded_index,
        columns: &columns,
        sort_column: &sort_column,
        sort_direction,
        title: format_title(&format!(
            "Allowed services ({})",
            app.iam_state.last_accessed_services.items.len()
        )),
        area: chunks[1],
        column_scroll: Some(&app.column_scroll),
        matches: column_filter::marks::<LastAccessedService, _>(
            &app.iam_state.last_accessed_filter,
            LastAccessedServiceColumn::ALL,
        ),
        row_scroll: &app.row_scroll,
        is_active: true,
        get_expanded_content: Some(Box::new(|service: &LastAccessedService| {
            plain_expanded_content(format!(
                "Service: {}\nPolicies granting permissions: {}\nLast accessed: {}",
                service.service, service.policies_granting, service.last_accessed
            ))
        })),
    };

    render_page_table(
        frame,
        app,
        config,
        Part::LastAccessed,
        "No services are allowed.",
        !app.iam_state.last_accessed_services.items.is_empty(),
    );

    // Render dropdown for history filter when focused (after table so it appears on top)
    if app.mode == Mode::FilterInput && app.iam_state.last_accessed_input_focus == HISTORY_FILTER {
        use crate::common::render_dropdown;
        let filter_names: Vec<&str> = AccessHistoryFilter::ALL.iter().map(|f| f.name()).collect();
        let selected_idx = AccessHistoryFilter::ALL
            .iter()
            .position(|f| *f == app.iam_state.last_accessed_history_filter)
            .unwrap_or(0);
        let controls_after = pagination.len() as u16 + 3;
        render_dropdown(
            frame,
            &filter_names,
            selected_idx,
            chunks[0],
            controls_after,
        );
    }
}

// IAM-specific helper functions
pub fn filtered_iam_users(app: &App) -> Vec<&IamUser> {
    let order = app
        .iam_state
        .users_sort
        .order(users_default_sort(), &app.iam_user_visible_column_ids);
    let table = &app.iam_state.users;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let filter = column_filter::of::<&IamUser, _>(&table.filter, UserColumn::all());
        let mut rows = filter_by_field(items, filter.free(), |r| &r.user_name);
        filter.retain(&mut rows, |row, column| column.render(&row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(crate::iam::UserColumn::from_id(id), &row)
        });
        rows
    })
}

pub fn filtered_iam_roles(app: &App) -> Vec<&IamRole> {
    let order = app
        .iam_state
        .roles_sort
        .order(roles_default_sort(), &app.iam_role_visible_column_ids);
    let table = &app.iam_state.roles;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let filter = column_filter::of::<IamRole, _>(&table.filter, RoleColumn::all());
        let mut rows = filter_by_field(items, filter.free(), |r| &r.role_name);
        filter.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(crate::iam::RoleColumn::from_id(id), row)
        });
        rows
    })
}

/// Canonical group-list rows: case-insensitive `contains` on `group_name`,
/// in the order chosen in Preferences, shared by the group-list renderer,
/// the group keyboard-action handlers, and `finder::related::selected` so
/// all three index the same ordered list.
pub fn filtered_iam_groups(app: &App) -> Vec<&IamGroup> {
    let order = app
        .iam_state
        .groups_sort
        .order(groups_default_sort(), &app.iam_group_visible_column_ids);
    let table = &app.iam_state.groups;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let filter = column_filter::of::<IamGroup, _>(&table.filter, GroupColumn::all());
        let mut rows = filter_by_field(items, filter.free(), |g| &g.group_name);
        filter.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(GroupColumn::from_name(id), row)
        });
        rows
    })
}

/// The Permissions policies rows of the entered user, role or group: the
/// name filter and the Type dropdown, in the order chosen in Preferences.
pub fn filtered_iam_policies(app: &App) -> Vec<&Policy> {
    let order = app
        .iam_state
        .policies_sort
        .order(policies_default_sort(), &app.iam_policy_visible_column_ids);
    let table = &app.iam_state.policies;
    let kind = &app.iam_state.policy_type_filter;
    let key = crate::table::order_key((&table.filter, kind, order));
    table.ordered(key, |items| {
        let terms = column_filter::of::<Policy, _>(&table.filter, PolicyColumn::ALL);
        let filter = terms.free().to_lowercase();
        let mut rows: Vec<&Policy> = items
            .iter()
            .filter(|p| filter.is_empty() || p.policy_name.to_lowercase().contains(&filter))
            .filter(|p| kind == "All types" || p.policy_type == *kind)
            .collect();
        terms.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(PolicyColumn::from_name(id), row)
        });
        rows
    })
}

/// The Users tab rows of the entered group, in the order chosen in
/// Preferences.
pub fn filtered_group_users(app: &App) -> Vec<&GroupUser> {
    let order = app
        .iam_state
        .group_users_sort
        .order(group_users_default_sort(), GROUP_USER_COLUMNS);
    let table = &app.iam_state.group_users;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let filter = column_filter::of::<GroupUser, _>(&table.filter, GroupUserColumn::ALL);
        let mut rows = filter_by_field(items, filter.free(), |u| &u.user_name);
        filter.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(GroupUserColumn::from_name(id), row)
        });
        rows
    })
}

pub fn filtered_tags(app: &App) -> Vec<&RoleTag> {
    let (sort, direction) = tags::sort_of(app.iam_state.role_tags_sort);
    let table = &app.iam_state.tags;
    tags::filtered_in(&table.items, &table.filter, sort, direction)
}

pub fn filtered_user_tags(app: &App) -> Vec<&UserTag> {
    let (sort, direction) = tags::sort_of(app.iam_state.user_tags_sort);
    let table = &app.iam_state.user_tags;
    tags::filtered_in(&table.items, &table.filter, sort, direction)
}

/// The columns of the Users tab of a group, all shown.
pub const GROUP_USER_COLUMNS: &[crate::common::ColumnId] =
    &["User name", "Groups", "Last activity", "Creation time"];

/// The order until a column is chosen in Sort by.
pub fn groups_default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new("Group name", SortDirection::Asc)
}

/// The order until a column is chosen in Sort by.
pub fn group_users_default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new("User name", SortDirection::Asc)
}

/// The order until a column is chosen in Sort by.
pub fn policies_default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new("Policy name", SortDirection::Asc)
}

/// The entered user, role or group shows its Permissions policies.
pub fn shows_policies(app: &App) -> bool {
    use crate::app::Service;
    let state = &app.iam_state;
    match app.current_service {
        Service::IamUsers => state.current_user.is_some() && state.user_tab == UserTab::Permissions,
        Service::IamRoles => state.current_role.is_some() && state.role_tab == RoleTab::Permissions,
        Service::IamUserGroups => {
            state.current_group.is_some() && state.group_tab == GroupTab::Permissions
        }
        _ => false,
    }
}

/// Header of the order in effect: the chosen column, else the table default.
fn group_sort_header(app: &App) -> (String, SortDirection) {
    app.iam_state.groups_sort.header(
        groups_default_sort(),
        &app.iam_group_visible_column_ids,
        |id| crate::sort::name::<IamGroup, _>(GroupColumn::from_name(id)),
    )
}

/// Header of the order in effect: the chosen column, else the table default.
fn policy_sort_header(app: &App) -> (String, SortDirection) {
    app.iam_state.policies_sort.header(
        policies_default_sort(),
        &app.iam_policy_visible_column_ids,
        |id| crate::sort::name::<Policy, _>(PolicyColumn::from_name(id)),
    )
}

/// Header of the order in effect: the chosen column, else the table default.
fn group_user_sort_header(app: &App) -> (String, SortDirection) {
    app.iam_state
        .group_users_sort
        .header(group_users_default_sort(), GROUP_USER_COLUMNS, |id| {
            crate::sort::name::<GroupUser, _>(GroupUserColumn::from_name(id))
        })
}

/// The columns of the Groups tab of a user, all shown.
pub const MEMBERSHIP_COLUMNS: &[crate::common::ColumnId] = &["Group name", "Attached policies"];

/// The columns of the Security credentials tab of a user, all shown.
pub const CREDENTIAL_COLUMNS: &[crate::common::ColumnId] = &[
    "Type",
    "Identifier",
    "Status",
    "Created",
    "Last used",
    "Last used Region",
    "Last used service",
];

/// The order until a column is chosen in Sort by.
pub fn credentials_default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new("Type", SortDirection::Asc)
}

/// The entered user shows its Security credentials tab.
pub fn shows_credentials(app: &App) -> bool {
    app.current_service == crate::app::Service::IamUsers
        && app.iam_state.current_user.is_some()
        && app.iam_state.user_tab == UserTab::SecurityCredentials
}

/// The Security credentials rows of the entered user, in the order chosen in
/// Preferences.
pub fn filtered_credentials(app: &App) -> Vec<&SecurityCredential> {
    let order = app
        .iam_state
        .credentials_sort
        .order(credentials_default_sort(), CREDENTIAL_COLUMNS);
    let table = &app.iam_state.user_credentials;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let filter = column_filter::of::<SecurityCredential, _>(
            &table.filter,
            SecurityCredentialColumn::ALL,
        );
        let mut rows = filter_by_field(items, filter.free(), |c| &c.identifier);
        filter.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(SecurityCredentialColumn::from_name(id), row)
        });
        rows
    })
}

/// Header of the order in effect: the chosen column, else the table default.
fn credential_sort_header(app: &App) -> (String, SortDirection) {
    app.iam_state
        .credentials_sort
        .header(credentials_default_sort(), CREDENTIAL_COLUMNS, |id| {
            crate::sort::name::<SecurityCredential, _>(SecurityCredentialColumn::from_name(id))
        })
}

/// The columns of the Last accessed (Access Advisor) tab, all shown.
pub const LAST_ACCESSED_COLUMNS: &[crate::common::ColumnId] =
    &["Service", "Policies granting permissions", "Last accessed"];

/// The order until a column is chosen in Sort by.
pub fn memberships_default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new("Group name", SortDirection::Asc)
}

/// The order until a column is chosen in Sort by: the latest use first.
pub fn last_accessed_default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new("Last accessed", SortDirection::Desc)
}

/// The entered user shows its Groups tab.
pub fn shows_memberships(app: &App) -> bool {
    app.current_service == crate::app::Service::IamUsers
        && app.iam_state.current_user.is_some()
        && app.iam_state.user_tab == UserTab::Groups
}

/// The entered user, role or group shows its Last accessed (Access
/// Advisor) tab.
pub fn shows_last_accessed(app: &App) -> bool {
    use crate::app::Service;
    let state = &app.iam_state;
    match app.current_service {
        Service::IamUsers => {
            state.current_user.is_some() && state.user_tab == UserTab::LastAccessed
        }
        Service::IamRoles => {
            state.current_role.is_some() && state.role_tab == RoleTab::LastAccessed
        }
        Service::IamUserGroups => {
            state.current_group.is_some() && state.group_tab == GroupTab::AccessAdvisor
        }
        _ => false,
    }
}

/// The Groups tab rows of the entered user, in the order chosen in
/// Preferences.
pub fn filtered_memberships(app: &App) -> Vec<&UserGroup> {
    let order = app
        .iam_state
        .memberships_sort
        .order(memberships_default_sort(), MEMBERSHIP_COLUMNS);
    let table = &app.iam_state.user_group_memberships;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let filter = column_filter::of::<UserGroup, _>(&table.filter, UserGroupColumn::ALL);
        let mut rows = filter_by_field(items, filter.free(), |g| &g.group_name);
        filter.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(UserGroupColumn::from_name(id), row)
        });
        rows
    })
}

/// A service unused in the tracking period has no date: it sorts last.
fn accessed(service: &LastAccessedService) -> bool {
    service.last_accessed != crate::iam::rows::NOT_ACCESSED
}

/// The Last accessed rows of the entered page: the service filter and the
/// access history dropdown, in the order chosen in Preferences.
pub fn filtered_last_accessed(app: &App) -> Vec<&LastAccessedService> {
    let state = &app.iam_state;
    let order = state
        .last_accessed_sort
        .order(last_accessed_default_sort(), LAST_ACCESSED_COLUMNS);
    let history = state.last_accessed_history_filter;
    let filter = &state.last_accessed_filter;
    let table = &state.last_accessed_services;
    let key = crate::table::order_key((filter, history as u8, order));
    table.ordered(key, |items| {
        let terms =
            column_filter::of::<LastAccessedService, _>(filter, LastAccessedServiceColumn::ALL);
        let mut rows: Vec<&LastAccessedService> =
            filter_by_field(items, terms.free(), |s| &s.service)
                .into_iter()
                .filter(|s| match history {
                    AccessHistoryFilter::NoFilter => true,
                    AccessHistoryFilter::ServicesAccessed => accessed(s),
                    AccessHistoryFilter::ServicesNotAccessed => !accessed(s),
                })
                .collect();
        terms.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            let column = LastAccessedServiceColumn::from_name(id);
            if matches!(column, Some(LastAccessedServiceColumn::LastAccessed)) && !accessed(row) {
                return String::new();
            }
            crate::sort::cell(column, row)
        });
        rows
    })
}

/// Header of the order in effect: the chosen column, else the table default.
fn membership_sort_header(app: &App) -> (String, SortDirection) {
    app.iam_state
        .memberships_sort
        .header(memberships_default_sort(), MEMBERSHIP_COLUMNS, |id| {
            crate::sort::name::<UserGroup, _>(UserGroupColumn::from_name(id))
        })
}

/// Header of the order in effect: the chosen column, else the table default.
fn last_accessed_sort_header(app: &App) -> (String, SortDirection) {
    app.iam_state.last_accessed_sort.header(
        last_accessed_default_sort(),
        LAST_ACCESSED_COLUMNS,
        |id| crate::sort::name::<LastAccessedService, _>(LastAccessedServiceColumn::from_name(id)),
    )
}

/// Read the users in-line (finder or bookmark open); the rows count as read.
pub async fn load_iam_users(app: &mut App) -> anyhow::Result<()> {
    app.iam_state.users.items = fetch_users(app.aws.config.clone()).await?.into();
    crate::iam::inventory::mark_loaded(app, crate::app::Service::IamUsers);
    Ok(())
}

/// ListUsers, then what each user signs in with (see
/// `rusticity_core::iam::UserCredentials`).
pub(crate) async fn fetch_users(config: rusticity_core::AwsConfig) -> anyhow::Result<Vec<IamUser>> {
    use rusticity_core::iam::utc;
    let client = rusticity_core::IamClient::new(config);
    let users = client.list_users().await.map_err(|e| anyhow::anyhow!(e))?;
    let names: Vec<String> = users.iter().map(|u| u.user_name().to_string()).collect();
    let read = client.user_credentials(&names).await;
    let now = chrono::Utc::now();
    Ok(users
        .iter()
        .zip(&read)
        .map(|(u, read)| {
            let listed = crate::iam::rows::ListedUser {
                name: u.user_name().to_string(),
                path: u.path().to_string(),
                arn: u.arn().to_string(),
                created: utc(u.create_date()),
                signed_in: u.password_last_used().and_then(utc),
            };
            crate::iam::rows::user(listed, read, now)
        })
        .collect())
}

/// Read the roles in-line (finder or bookmark open); the rows count as read.
pub async fn load_iam_roles(app: &mut App) -> anyhow::Result<()> {
    let last_activity = crate::iam::inventory::reads_role_last_activity(app);
    app.iam_state.roles.items = fetch_roles(app.aws.config.clone(), last_activity)
        .await?
        .into();
    crate::iam::inventory::mark_loaded(app, crate::app::Service::IamRoles);
    Ok(())
}

/// ListRoles, with each trust policy. Last activity is read, one GetRole a
/// role, only when `last_activity` (its column is shown); else it stays
/// empty.
pub(crate) async fn fetch_roles(
    config: rusticity_core::AwsConfig,
    last_activity: bool,
) -> anyhow::Result<Vec<IamRole>> {
    let client = rusticity_core::IamClient::new(config);
    let roles = client.list_roles().await.map_err(|e| anyhow::anyhow!(e))?;
    let last_used = if last_activity {
        let names: Vec<String> = roles.iter().map(|r| r.role_name().to_string()).collect();
        client.roles_last_used(&names).await
    } else {
        Vec::new()
    };

    let roles: Vec<IamRole> = roles
        .into_iter()
        .enumerate()
        .map(|(index, r)| {
            let trusted_entities = r
                .assume_role_policy_document()
                .and_then(|doc| {
                    let decoded = urlencoding::decode(doc).ok()?;
                    let policy: serde_json::Value = serde_json::from_str(&decoded).ok()?;
                    let statements = policy.get("Statement")?.as_array()?;

                    let mut entities = Vec::new();
                    for stmt in statements {
                        if let Some(principal) = stmt.get("Principal") {
                            if let Some(service) = principal.get("Service") {
                                if let Some(s) = service.as_str() {
                                    let clean = s.replace(".amazonaws.com", "");
                                    entities.push(format!("AWS Service: {}", clean));
                                } else if let Some(arr) = service.as_array() {
                                    for s in arr {
                                        if let Some(s) = s.as_str() {
                                            let clean = s.replace(".amazonaws.com", "");
                                            entities.push(format!("AWS Service: {}", clean));
                                        }
                                    }
                                }
                            }
                            if let Some(aws) = principal.get("AWS") {
                                if let Some(a) = aws.as_str() {
                                    if a.starts_with("arn:aws:iam::") {
                                        if let Some(account) = a.split(':').nth(4) {
                                            entities.push(format!("Account: {}", account));
                                        }
                                    } else {
                                        entities.push(format!("Account: {}", a));
                                    }
                                } else if let Some(arr) = aws.as_array() {
                                    for a in arr {
                                        if let Some(a) = a.as_str() {
                                            if a.starts_with("arn:aws:iam::") {
                                                if let Some(account) = a.split(':').nth(4) {
                                                    entities.push(format!("Account: {}", account));
                                                }
                                            } else {
                                                entities.push(format!("Account: {}", a));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Some(entities.join(", "))
                })
                .unwrap_or_default();

            let last_activity = last_used
                .get(index)
                .map(crate::iam::rows::role_last_activity)
                .unwrap_or_default();

            IamRole {
                role_name: r.role_name().to_string(),
                path: r.path().to_string(),
                trusted_entities,
                last_activity,
                arn: r.arn().to_string(),
                creation_time: {
                    let dt = r.create_date();
                    let timestamp = dt.secs();
                    let datetime =
                        chrono::DateTime::from_timestamp(timestamp, 0).unwrap_or_default();
                    datetime.format("%Y-%m-%d %H:%M:%S (UTC)").to_string()
                },
                description: r.description().unwrap_or("").to_string(),
                max_session_duration: r.max_session_duration(),
            }
        })
        .collect();

    Ok(roles)
}

/// Read the user groups in-line (finder or bookmark open); the rows count as
/// read.
pub async fn load_iam_user_groups(app: &mut App) -> anyhow::Result<()> {
    app.iam_state.groups.items = fetch_groups(app.aws.config.clone()).await?.into();
    crate::iam::inventory::mark_loaded(app, crate::app::Service::IamUserGroups);
    Ok(())
}

/// ListGroups, then each group's members and policies (see
/// `rusticity_core::iam::GroupFacts`).
pub(crate) async fn fetch_groups(
    config: rusticity_core::AwsConfig,
) -> anyhow::Result<Vec<IamGroup>> {
    use rusticity_core::iam::utc;
    let client = rusticity_core::IamClient::new(config);
    let groups = client.list_groups().await.map_err(|e| anyhow::anyhow!(e))?;
    let names: Vec<String> = groups.iter().map(|g| g.group_name().to_string()).collect();
    let read = client.group_facts(&names).await;
    Ok(groups
        .iter()
        .zip(&read)
        .map(|(g, read)| IamGroup {
            group_name: g.group_name().to_string(),
            path: g.path().to_string(),
            users: crate::iam::rows::group_users(read),
            permissions: crate::iam::rows::group_permissions(read),
            creation_time: crate::common::format_optional_timestamp(utc(g.create_date())),
            arn: g.arn().to_string(),
        })
        .collect())
}

/// Header of the order in effect: the chosen column, else the table default.
fn user_sort_header(app: &App) -> (String, SortDirection) {
    app.iam_state.users_sort.header(
        users_default_sort(),
        &app.iam_user_visible_column_ids,
        |id| crate::sort::name::<&IamUser, _>(crate::iam::UserColumn::from_id(id)),
    )
}

/// Header of the order in effect: the chosen column, else the table default.
fn role_sort_header(app: &App) -> (String, SortDirection) {
    app.iam_state.roles_sort.header(
        roles_default_sort(),
        &app.iam_role_visible_column_ids,
        |id| crate::sort::name::<IamRole, _>(crate::iam::RoleColumn::from_id(id)),
    )
}

/// The order until a column is chosen in Sort by.
pub fn users_default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new(crate::iam::UserColumn::UserName.id(), SortDirection::Asc)
}

/// The order until a column is chosen in Sort by.
pub fn roles_default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new(crate::iam::RoleColumn::RoleName.id(), SortDirection::Asc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_policy_input_focus_next() {
        assert_eq!(
            InputFocus::Filter.next(&POLICY_FILTER_CONTROLS),
            POLICY_TYPE_DROPDOWN
        );
        assert_eq!(
            POLICY_TYPE_DROPDOWN.next(&POLICY_FILTER_CONTROLS),
            InputFocus::Pagination
        );
        assert_eq!(
            InputFocus::Pagination.next(&POLICY_FILTER_CONTROLS),
            InputFocus::Filter
        );
    }

    #[test]
    fn test_policy_input_focus_prev() {
        assert_eq!(
            InputFocus::Filter.prev(&POLICY_FILTER_CONTROLS),
            InputFocus::Pagination
        );
        assert_eq!(
            InputFocus::Pagination.prev(&POLICY_FILTER_CONTROLS),
            POLICY_TYPE_DROPDOWN
        );
        assert_eq!(
            POLICY_TYPE_DROPDOWN.prev(&POLICY_FILTER_CONTROLS),
            InputFocus::Filter
        );
    }

    #[test]
    fn test_role_input_focus_next() {
        assert_eq!(
            InputFocus::Filter.next(&ROLE_FILTER_CONTROLS),
            InputFocus::Pagination
        );
        assert_eq!(
            InputFocus::Pagination.next(&ROLE_FILTER_CONTROLS),
            InputFocus::Filter
        );
    }

    #[test]
    fn test_role_input_focus_prev() {
        assert_eq!(
            InputFocus::Filter.prev(&ROLE_FILTER_CONTROLS),
            InputFocus::Pagination
        );
        assert_eq!(
            InputFocus::Pagination.prev(&ROLE_FILTER_CONTROLS),
            InputFocus::Filter
        );
    }

    #[test]
    fn test_rounded_block_for_summary() {
        use ratatui::prelude::Rect;
        let block = titled_block("Summary");
        let area = Rect::new(0, 0, 60, 15);
        let inner = block.inner(area);
        assert_eq!(inner.width, 58);
        assert_eq!(inner.height, 13);
    }

    #[test]
    fn test_user_summary_uses_dynamic_height() {
        use crate::ui::{calculate_dynamic_height, labeled_field};
        // Verify user summary height accounts for column packing
        let summary_lines = vec![
            labeled_field("ARN", "arn:aws:iam::123456789012:user/test"),
            labeled_field("Console access", "Enabled"),
            labeled_field("Access key", "AKIA..."),
            labeled_field("Created", "2024-01-01"),
            labeled_field("Last console sign-in", "2024-12-11"),
        ];
        let width = 200;
        let height = calculate_dynamic_height(&summary_lines, width);
        // With 5 fields and wide width, should pack into 3 rows or less
        assert!(height <= 3, "Expected 3 rows or less, got {}", height);
    }
}
