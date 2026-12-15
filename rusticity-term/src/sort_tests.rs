//! App-level tests for the shared sort chooser: one "Sort by" section where
//! Space picks a column ascending and Space again flips its direction. The
//! choice orders the table, selection, copy and header alike.
use crate::app::{App, Service};
use crate::common::SortDirection;
use crate::keymap::{Action, Mode};
use crate::preferences::{bindings, PreferenceRow};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::rds::RdsInstance;

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(240, 40)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

/// Press Space on the "Sort by" row `value` of the table on screen.
pub(crate) fn sort_by(app: &mut App, value: &str) {
    let model = bindings::active(app).unwrap();
    let index = model
        .rows()
        .iter()
        .position(|row| matches!(row, PreferenceRow::Sort { value: v, .. } if *v == value))
        .unwrap_or_else(|| panic!("no Sort by row {value}"));
    app.mode = Mode::ColumnSelector;
    app.column_selector_index = index;
    app.handle_action(Action::ToggleColumn);
    app.mode = Mode::Normal;
}

/// The selected "Sort by" row and its direction.
fn selected(
    model: &crate::preferences::Preferences,
) -> Option<(&'static str, Option<SortDirection>)> {
    model.rows().iter().find_map(|row| match row {
        PreferenceRow::Sort {
            value,
            selected: true,
            direction,
            ..
        } => Some((*value, *direction)),
        _ => None,
    })
}

fn sort_values(model: &crate::preferences::Preferences) -> Vec<&'static str> {
    model
        .rows()
        .iter()
        .filter_map(|row| match row {
            PreferenceRow::Sort { value, .. } => Some(*value),
            _ => None,
        })
        .collect()
}

fn rds_app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.current_service = Service::RdsInstances;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.rds_state.instances.items = [("db-10", "postgres"), ("db-2", "mysql"), ("db-1", "aurora")]
        .into_iter()
        .map(|(id, engine)| RdsInstance {
            identifier: id.into(),
            arn: format!("arn:aws:rds:us-east-2:123456789012:db:{id}"),
            engine: engine.into(),
            ..Default::default()
        })
        .collect();
    crate::rds::inventory::mark_loaded(&mut app);
    app
}

fn rds_order(app: &App) -> Vec<String> {
    crate::ui::rds::filtered_instances(app)
        .iter()
        .map(|r| r.identifier.clone())
        .collect()
}

#[test]
fn one_section_shows_the_order_in_effect_with_its_arrow() {
    use crate::rds::instance::Column;
    let app = rds_app();
    assert_eq!(rds_order(&app), ["db-1", "db-2", "db-10"]);
    let model = bindings::active(&app).unwrap();
    assert_eq!(
        selected(&model),
        Some((Column::Identifier.id(), Some(SortDirection::Asc)))
    );
    assert!(!model
        .rows()
        .iter()
        .any(|r| matches!(r, PreferenceRow::Section("Sort direction"))));
    assert!(screen(&app).contains("DB identifier ↑"));
}

#[test]
fn space_picks_ascending_then_flips_and_everything_follows() {
    use crate::rds::instance::Column;
    let mut app = rds_app();
    app.rds_state.instances.selected = 2;
    sort_by(&mut app, Column::Engine.id());
    assert_eq!(
        rds_order(&app),
        ["db-1", "db-2", "db-10"],
        "aurora, mysql, postgres"
    );
    assert_eq!(
        app.rds_state.instances.selected, 0,
        "the new order starts at the top"
    );
    sort_by(&mut app, Column::Engine.id());
    assert_eq!(rds_order(&app), ["db-10", "db-2", "db-1"]);
    let model = bindings::active(&app).unwrap();
    assert_eq!(
        selected(&model),
        Some((Column::Engine.id(), Some(SortDirection::Desc)))
    );
    let text = screen(&app);
    assert!(text.contains("Engine ↓") && !text.contains("DB identifier ↑"));
    assert_eq!(
        crate::rds::actions::selected_arn(&app).as_deref(),
        Some("arn:aws:rds:us-east-2:123456789012:db:db-10"),
        "copy follows the order on screen"
    );
}

#[test]
fn hiding_the_sort_column_falls_back_to_the_default_order() {
    use crate::rds::instance::Column;
    let mut app = rds_app();
    sort_by(&mut app, Column::Engine.id());
    sort_by(&mut app, Column::Engine.id());
    app.rds_state
        .visible_column_ids
        .retain(|id| *id != Column::Engine.id());
    assert_eq!(rds_order(&app), ["db-1", "db-2", "db-10"]);
    let model = bindings::active(&app).unwrap();
    assert_eq!(selected(&model).map(|s| s.0), Some(Column::Identifier.id()));
    assert!(!sort_values(&model).contains(&Column::Engine.id()));
}

#[test]
fn every_table_offers_one_sort_section_that_toggles() {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.service_selected = true;
    for service in [
        Service::RdsInstances,
        Service::Ec2Instances,
        Service::VpcVpcs,
        Service::SecretsManagerSecrets,
        Service::AcmCertificates,
        Service::SqsQueues,
        Service::LambdaFunctions,
        Service::LambdaApplications,
        Service::DynamoDbTables,
        Service::KmsKeys,
        Service::SnsTopics,
        Service::StepFunctionsStateMachines,
        Service::EventBridgeEventBuses,
        Service::Ec2LoadBalancers,
        Service::Ec2TargetGroups,
        Service::EcrRepositories,
        Service::EfsFileSystems,
        Service::FsxFileSystems,
        Service::CloudWatchLogGroups,
        Service::ApiGatewayApis,
        Service::CloudFormationStacks,
        Service::IamUsers,
        Service::IamRoles,
        Service::IamUserGroups,
        Service::CloudWatchAlarms,
    ] {
        app.current_service = service;
        app.mode = Mode::Normal;
        let model = bindings::model_for(&app, service);
        let values = sort_values(&model);
        let column = *values
            .first()
            .unwrap_or_else(|| panic!("{service:?} lists its columns"));
        let before = selected(&model).unwrap();
        assert!(before.1.is_some(), "{service:?} marks its default order");
        sort_by(&mut app, column);
        let after = selected(&bindings::model_for(&app, service)).unwrap();
        let expected = if before.0 == column {
            // The column already in effect flips.
            match before.1 {
                Some(SortDirection::Asc) => SortDirection::Desc,
                _ => SortDirection::Asc,
            }
        } else {
            SortDirection::Asc
        };
        assert_eq!(after, (column, Some(expected)), "{service:?} first press");
        sort_by(&mut app, column);
        let again = selected(&bindings::model_for(&app, service)).unwrap();
        assert_ne!(again.1, after.1, "{service:?} second press flips");
    }
}

#[test]
fn ec2_selection_and_screen_use_one_list() {
    use crate::app::Ec2Instance;
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.current_service = Service::Ec2Instances;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ec2_state.table.items = ["i-0b", "i-0a", "i-0c"]
        .into_iter()
        .map(|id| Ec2Instance {
            instance_id: id.into(),
            name: format!("{id}-name"),
            state: "running".into(),
            ..Default::default()
        })
        .collect();
    sort_by(&mut app, crate::ec2::Column::InstanceId.id());
    let ids = |app: &App| -> Vec<String> {
        crate::ui::ec2::filtered_ec2_instances(app)
            .iter()
            .map(|i| i.instance_id.clone())
            .collect()
    };
    assert_eq!(
        ids(&app),
        ["i-0a", "i-0b", "i-0c"],
        "a new column starts ascending"
    );
    app.ec2_state.table.items[0].key_name = "deploy".into();
    app.ec2_state.table.filter = "deploy".into();
    assert_eq!(ids(&app), ["i-0b"], "filter by key pair name, as on screen");
}

#[test]
fn every_list_starts_in_its_default_order_and_marks_it() {
    use SortDirection::{Asc, Desc};
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.service_selected = true;
    app.mode = Mode::Normal;
    for (service, column, direction) in [
        (
            Service::SqsQueues,
            crate::sqs::queue::Column::Name.id(),
            Asc,
        ),
        (
            Service::LambdaFunctions,
            crate::lambda::FunctionColumn::LastModified.id(),
            Desc,
        ),
        (
            Service::LambdaApplications,
            crate::lambda::ApplicationColumn::LastModified.id(),
            Desc,
        ),
        (
            Service::DynamoDbTables,
            crate::dynamodb::table::Column::Name.id(),
            Asc,
        ),
        (Service::KmsKeys, crate::kms::key::Column::Alias.id(), Asc),
        (
            Service::SnsTopics,
            crate::sns::columns::Column::Name.id(),
            Asc,
        ),
        (
            Service::StepFunctionsStateMachines,
            crate::stepfunctions::columns::Column::Name.id(),
            Asc,
        ),
        (
            Service::EcrRepositories,
            crate::ecr::repo::Column::Name.id(),
            Asc,
        ),
        (
            Service::EfsFileSystems,
            crate::efs::fs::Column::CreationTime.id(),
            Desc,
        ),
        (
            Service::FsxFileSystems,
            crate::fsx::fs::Column::CreationTime.id(),
            Desc,
        ),
        (
            Service::CloudWatchLogGroups,
            crate::cw::logs::LogGroupColumn::LogGroup.id(),
            Asc,
        ),
        (Service::ApiGatewayApis, "Name", Asc),
        (
            Service::CloudFormationStacks,
            crate::cfn::Column::CreatedTime.id(),
            Desc,
        ),
        (
            Service::IamUsers,
            crate::iam::UserColumn::UserName.id(),
            Asc,
        ),
        (
            Service::IamRoles,
            crate::iam::RoleColumn::RoleName.id(),
            Asc,
        ),
        (Service::IamUserGroups, "Group name", Asc),
        (
            Service::CloudWatchAlarms,
            crate::cw::AlarmColumn::Name.id(),
            Asc,
        ),
        (Service::EventBridgeEventBuses, "Name", Asc),
        (Service::Ec2LoadBalancers, "Name", Asc),
        (Service::Ec2TargetGroups, "Name", Asc),
    ] {
        app.current_service = service;
        let model = bindings::model_for(&app, service);
        assert_eq!(
            selected(&model),
            Some((column, Some(direction))),
            "{service:?}"
        );
        assert!(
            model.rows().iter().all(|row| !matches!(
                row,
                PreferenceRow::Sort { label, .. } if *label == "Default order"
            )),
            "{service:?} offers no Default order row"
        );
    }
}

mod choice_tables {
    use super::*;

    #[test]
    fn sort_by_marks_the_default_and_offers_no_default_order_row() {
        let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
        app.service_selected = true;
        app.current_service = Service::SqsQueues;
        app.mode = Mode::Normal;
        let name = crate::sqs::queue::Column::Name.id();
        let model = bindings::model_for(&app, Service::SqsQueues);
        assert_eq!(sort_values(&model)[0], name);
        assert_eq!(selected(&model), Some((name, Some(SortDirection::Asc))));
        assert!(model.rows().iter().all(|row| !matches!(
            row,
            PreferenceRow::Sort { label, .. } if *label == "Default order"
        )));
        sort_by(&mut app, name);
        assert_eq!(
            selected(&bindings::model_for(&app, Service::SqsQueues)),
            Some((name, Some(SortDirection::Desc))),
            "the default column in effect flips"
        );
    }

    #[test]
    fn sqs_queues_start_by_name_and_follow_the_choice() {
        use crate::sqs::queue::Queue;
        let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.sqs_state.queues.items = ["orders-10", "orders-2", "audit"]
            .into_iter()
            .map(|name| Queue {
                name: name.into(),
                ..Default::default()
            })
            .collect();
        let order = |app: &App| -> Vec<String> {
            crate::ui::sqs::visible_queues(app)
                .iter()
                .map(|q| q.name.clone())
                .collect()
        };
        assert_eq!(
            order(&app),
            ["audit", "orders-2", "orders-10"],
            "the default order: Name, ascending"
        );
        assert!(screen(&app).contains("Name ↑"));
        sort_by(&mut app, crate::sqs::queue::Column::Name.id());
        assert_eq!(order(&app), ["orders-10", "orders-2", "audit"]);
        assert!(screen(&app).contains("Name ↓"));
        app.sqs_visible_column_ids
            .retain(|id| *id != crate::sqs::queue::Column::Name.id());
        assert_eq!(
            order(&app),
            ["audit", "orders-2", "orders-10"],
            "a hidden choice gives way to the default"
        );
    }

    #[test]
    fn eventbridge_rules_sort_by_their_cells() {
        let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
        app.aws.config.account_id = "123456789012".into();
        app.service_selected = true;
        app.current_service = Service::EventBridgeEventBuses;
        app.mode = Mode::Normal;
        app.eventbridge_state.buses.rows.items = vec![rusticity_core::EventBus {
            name: "default".into(),
            arn: "arn:aws:events:us-east-2:123456789012:event-bus/default".into(),
            ..Default::default()
        }]
        .into();
        app.handle_action(Action::Select);
        app.eventbridge_state.bus.as_mut().unwrap().rules.rows.items = ["zeta", "alpha", "mid"]
            .into_iter()
            .map(|name| rusticity_core::EventRule {
                name: name.into(),
                arn: format!("arn:aws:events:us-east-2:123456789012:rule/{name}"),
                ..Default::default()
            })
            .collect();
        // Name ascending is the default, so one press flips it.
        sort_by(&mut app, "Name");
        let names: Vec<_> = app
            .eventbridge_state
            .bus
            .as_ref()
            .unwrap()
            .rules
            .filtered()
            .iter()
            .map(|r| r.name.clone())
            .collect();
        assert_eq!(names, ["zeta", "mid", "alpha"]);
        assert!(screen(&app).contains("Name ↓"));
    }
}

/// IAM tables and the alarms list order their rows by the shared chooser:
/// the default order from the first draw, the header arrow on its column,
/// and Sort by in Preferences, with the keys on the same rows.
mod iam_and_alarms {
    use super::*;
    use crate::iam::{GroupUser, IamGroup, Policy, RoleTag, UserTag};
    use crate::ui::iam::{GroupTab, RoleTab, UserTab};

    fn app(service: Service) -> App {
        let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
        app.current_service = service;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app
    }

    fn policy(name: &str, kind: &str) -> Policy {
        Policy {
            policy_name: name.into(),
            policy_type: kind.into(),
            attached_via: "Direct".into(),
            attached_entities: "-".into(),
            description: "-".into(),
            creation_time: "-".into(),
            edited_time: "-".into(),
            policy_arn: None,
            source: None,
        }
    }

    fn policy_names(app: &App) -> Vec<String> {
        crate::ui::iam::filtered_iam_policies(app)
            .iter()
            .map(|p| p.policy_name.clone())
            .collect()
    }

    #[test]
    fn user_groups_list_orders_by_name_and_follows_sort_by() {
        let mut app = app(Service::IamUserGroups);
        app.iam_state.groups.items = [("ops", "1"), ("admins", "12"), ("dev", "3")]
            .into_iter()
            .map(|(name, users)| IamGroup {
                group_name: name.into(),
                users: users.into(),
                ..Default::default()
            })
            .collect();
        let names = |app: &App| -> Vec<String> {
            crate::ui::iam::filtered_iam_groups(app)
                .iter()
                .map(|g| g.group_name.clone())
                .collect()
        };
        assert_eq!(names(&app), ["admins", "dev", "ops"]);
        assert!(screen(&app).contains("Group name ↑"));
        sort_by(&mut app, "Users");
        assert_eq!(names(&app), ["ops", "dev", "admins"], "1, 3, 12");
        assert!(screen(&app).contains("Users ↑"));
        // Enter opens the row on screen.
        app.iam_state.groups.selected = 0;
        app.handle_action(Action::Select);
        assert_eq!(app.iam_state.current_group.as_deref(), Some("ops"));
    }

    #[test]
    fn permissions_policies_order_on_every_iam_page() {
        for service in [Service::IamUsers, Service::IamRoles, Service::IamUserGroups] {
            let mut app = app(service);
            match service {
                Service::IamUsers => {
                    app.iam_state.current_user = Some("alice".into());
                    app.iam_state.user_tab = UserTab::Permissions;
                }
                Service::IamRoles => {
                    app.iam_state.current_role = Some("web".into());
                    app.iam_state.role_tab = RoleTab::Permissions;
                }
                _ => {
                    app.iam_state.current_group = Some("admins".into());
                    app.iam_state.group_tab = GroupTab::Permissions;
                }
            }
            crate::iam::page::mark_loaded(&mut app);
            app.iam_state.policies.items = vec![
                policy("ZetaAccess", "AWS managed"),
                policy("inline-deploy", "Inline"),
                policy("BetaAccess", "Customer managed"),
            ]
            .into();
            assert_eq!(
                policy_names(&app),
                ["BetaAccess", "inline-deploy", "ZetaAccess"],
                "{service:?} starts by name, in any case"
            );
            assert!(
                screen(&app).contains("Policy name ↑"),
                "{service:?} marks the order"
            );
            sort_by(&mut app, "Type");
            assert_eq!(
                policy_names(&app),
                ["ZetaAccess", "BetaAccess", "inline-deploy"],
                "{service:?} follows Sort by"
            );
            let text = screen(&app);
            assert!(text.contains("Type ↑"), "{service:?}");
            // The longest type shows whole, never cut to "Customer mana".
            assert!(text.contains("Customer managed"), "{service:?}");
        }
    }

    #[test]
    fn group_users_tab_preferences_follow_the_tab_and_order_it() {
        let mut app = app(Service::IamUserGroups);
        app.iam_state.current_group = Some("admins".into());
        app.iam_state.group_tab = GroupTab::Users;
        crate::iam::page::mark_loaded(&mut app);
        app.iam_state.group_users.items = [("carol", "2024"), ("alice", "2026"), ("bob", "2025")]
            .into_iter()
            .map(|(name, created)| GroupUser {
                user_name: name.into(),
                groups: "-".into(),
                last_activity: "-".into(),
                creation_time: format!("{created}-01-01 00:00:00 (UTC)"),
            })
            .collect();
        let model = bindings::active(&app).unwrap();
        let columns: Vec<String> = model
            .rows()
            .iter()
            .filter_map(|row| match row {
                PreferenceRow::Column(c) => Some(c.label.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(
            columns,
            ["User name", "Groups", "Last activity", "Creation time"],
            "the tab on screen, not the groups list"
        );
        let names = |app: &App| -> Vec<String> {
            crate::ui::iam::filtered_group_users(app)
                .iter()
                .map(|u| u.user_name.clone())
                .collect()
        };
        assert_eq!(names(&app), ["alice", "bob", "carol"]);
        assert!(screen(&app).contains("User name ↑"));
        sort_by(&mut app, "Creation time");
        assert_eq!(names(&app), ["carol", "bob", "alice"]);
    }

    #[test]
    fn role_and_user_tags_order_by_key_and_follow_sort_by() {
        let mut role = app(Service::IamRoles);
        role.iam_state.current_role = Some("web".into());
        role.iam_state.role_tab = RoleTab::Tags;
        crate::iam::page::mark_loaded(&mut role);
        role.iam_state.tags.items = vec![
            RoleTag {
                key: "team".into(),
                value: "core".into(),
            },
            RoleTag {
                key: "env".into(),
                value: "prod".into(),
            },
        ]
        .into();
        let keys = |app: &App| -> Vec<String> {
            crate::ui::iam::filtered_tags(app)
                .iter()
                .map(|t| t.key.clone())
                .collect()
        };
        assert_eq!(keys(&role), ["env", "team"]);
        assert!(screen(&role).contains("Key ↑"));
        sort_by(&mut role, "Value");
        assert_eq!(keys(&role), ["team", "env"], "core before prod");
        assert!(screen(&role).contains("Value ↑"));

        let mut user = app(Service::IamUsers);
        user.iam_state.current_user = Some("alice".into());
        user.iam_state.user_tab = UserTab::Tags;
        crate::iam::page::mark_loaded(&mut user);
        user.iam_state.user_tags.items = vec![
            UserTag {
                key: "team".into(),
                value: "core".into(),
            },
            UserTag {
                key: "env".into(),
                value: "prod".into(),
            },
        ]
        .into();
        let keys = |app: &App| -> Vec<String> {
            crate::ui::iam::filtered_user_tags(app)
                .iter()
                .map(|t| t.key.clone())
                .collect()
        };
        assert_eq!(keys(&user), ["env", "team"]);
        sort_by(&mut user, "Key");
        assert_eq!(keys(&user), ["team", "env"], "Key flips to descending");
    }

    #[test]
    fn alarms_order_by_name_and_follow_sort_by() {
        use crate::cw::{Alarm, AlarmColumn};
        let mut app = app(Service::CloudWatchAlarms);
        app.alarms_state.table.items = [("disk", "OK"), ("cpu", "ALARM"), ("mem", "OK")]
            .into_iter()
            .map(|(name, state)| Alarm {
                name: name.into(),
                state: state.into(),
                ..Default::default()
            })
            .collect();
        let names = |app: &App| -> Vec<String> {
            crate::ui::cw::alarms::shown_alarms(app)
                .iter()
                .map(|a| a.name.clone())
                .collect()
        };
        assert_eq!(names(&app), ["cpu", "disk", "mem"]);
        assert!(screen(&app).contains("Name ↑"));
        sort_by(&mut app, AlarmColumn::State.id());
        assert_eq!(
            names(&app),
            ["cpu", "disk", "mem"],
            "In alarm before OK; ties keep the order they were read in"
        );
        sort_by(&mut app, AlarmColumn::Name.id());
        sort_by(&mut app, AlarmColumn::Name.id());
        assert_eq!(names(&app), ["mem", "disk", "cpu"], "Name descending");
        // Enter opens the alarm on screen.
        app.alarms_state.table.selected = 0;
        crate::cw::actions::alarms_select_item(&mut app);
        assert_eq!(app.alarms_state.current_alarm.as_deref(), Some("mem"));
    }
}
