use super::*;
use crate::iam::RoleColumn;
use crate::preferences::{bindings, PreferenceRow};

fn roles_list() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.service_selected = true;
    app.current_service = Service::IamRoles;
    app.mode = Mode::ColumnSelector;
    mark_loaded(&mut app, Service::IamRoles);
    app
}

fn toggle(app: &mut App, column: RoleColumn) {
    let model = bindings::active(app).unwrap();
    app.column_selector_index = model
        .rows()
        .iter()
        .position(|row| matches!(row, PreferenceRow::Column(c) if c.id == column.id()))
        .unwrap();
    app.handle_action(Action::ToggleColumn);
}

#[test]
fn role_last_activity_is_read_only_while_its_column_is_shown() {
    let mut app = roles_list();
    assert!(
        !reads_role_last_activity(&app),
        "hidden by default: one GetRole a role is not read"
    );
    toggle(&mut app, RoleColumn::LastActivity);
    assert!(reads_role_last_activity(&app));
    assert!(
        app.iam_state.roles_inventory.is_busy(),
        "showing it reads the roles again, with it"
    );

    mark_loaded(&mut app, Service::IamRoles);
    toggle(&mut app, RoleColumn::LastActivity);
    assert!(!reads_role_last_activity(&app));
    assert!(
        !app.iam_state.roles_inventory.is_busy(),
        "hiding it reads nothing"
    );

    // Another column never reads the roles again.
    toggle(&mut app, RoleColumn::Path);
    assert!(!app.iam_state.roles_inventory.is_busy());
}
