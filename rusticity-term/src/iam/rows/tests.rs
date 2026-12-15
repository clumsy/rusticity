use super::*;
use chrono::TimeZone;

fn at(y: i32, m: u32, d: u32) -> Option<DateTime<Utc>> {
    Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).single()
}

fn listed(signed_in: Option<DateTime<Utc>>) -> ListedUser {
    ListedUser {
        name: "alice".into(),
        path: "/".into(),
        arn: "arn:aws:iam::123456789012:user/alice".into(),
        created: at(2023, 1, 1),
        signed_in,
    }
}

fn key(
    id: &str,
    active: bool,
    created: u32,
    used: Result<Option<DateTime<Utc>>, String>,
) -> AccessKey {
    AccessKey {
        id: id.into(),
        active,
        created: at(2024, created, 1),
        last_used: used,
    }
}

fn read() -> UserCredentials {
    UserCredentials {
        groups: Ok(vec!["admins".into(), "dev".into()]),
        mfa_devices: Ok(vec![
            "arn:aws:iam::123456789012:mfa/phone".into(),
            "GAHT12345678".into(),
            "arn:aws:iam::123456789012:mfa/tablet".into(),
        ]),
        access_keys: Ok(vec![
            key("AKIAOLD", true, 1, Ok(at(2024, 5, 1))),
            key("AKIANEW", false, 3, Ok(None)),
        ]),
        console_access: Ok(true),
    }
}

#[test]
fn a_user_row_shows_each_value_read() {
    let now = at(2024, 7, 1).unwrap();
    let row = user(listed(at(2024, 6, 1)), &read(), now);
    assert_eq!(row.groups, "admins, dev");
    assert_eq!(row.mfa, "Virtual, Hardware", "each device type once");
    assert_eq!(row.access_key_id, "Active - AKIAOLD, Inactive - AKIANEW");
    assert_eq!(row.active_key_age, "182 days", "the oldest active key");
    assert_eq!(row.access_key_last_used, "2024-05-01 00:00:00 (UTC)");
    assert_eq!(row.console_last_sign_in, "2024-06-01 00:00:00 (UTC)");
    assert_eq!(
        row.last_activity, "2024-06-01 00:00:00 (UTC)",
        "the later of sign-in and key use"
    );
    assert_eq!(row.console_access, "Enabled");
    assert_eq!(row.creation_time, "2023-01-01 00:00:00 (UTC)");

    let row = user(listed(at(2024, 4, 1)), &read(), at(2024, 1, 2).unwrap());
    assert_eq!(row.last_activity, "2024-05-01 00:00:00 (UTC)");
    assert_eq!(row.active_key_age, "1 day");
}

#[test]
fn a_user_with_nothing_shows_no_values_not_unavailable() {
    let none = UserCredentials {
        groups: Ok(vec![]),
        mfa_devices: Ok(vec![]),
        access_keys: Ok(vec![key("AKIAOFF", false, 1, Ok(None))]),
        console_access: Ok(false),
    };
    let row = user(listed(None), &none, at(2024, 2, 1).unwrap());
    assert_eq!(row.groups, "-");
    assert_eq!(row.mfa, "None", "as the console says it");
    assert_eq!(row.access_key_id, "Inactive - AKIAOFF");
    assert_eq!(row.active_key_age, "-", "no active key");
    assert_eq!(row.access_key_last_used, "-");
    assert_eq!(row.console_last_sign_in, "-");
    assert_eq!(row.last_activity, "-");
    assert_eq!(row.console_access, "Disabled");
}

#[test]
fn a_failed_read_marks_only_its_own_values_unavailable() {
    let denied = || Err::<Vec<String>, _>("AccessDenied".to_string());
    let failed = UserCredentials {
        groups: denied(),
        mfa_devices: denied(),
        access_keys: Ok(vec![key("AKIAOLD", true, 1, Err("Throttling".into()))]),
        console_access: Err("AccessDenied".into()),
    };
    let row = user(listed(at(2024, 6, 1)), &failed, at(2024, 7, 1).unwrap());
    assert_eq!(row.groups, UNAVAILABLE);
    assert_eq!(row.mfa, UNAVAILABLE, "never None");
    assert_eq!(
        row.console_access, UNAVAILABLE,
        "a failed login profile read is not a missing password"
    );
    // The key is known; when it was last used is not.
    assert_eq!(row.access_key_id, "Active - AKIAOLD");
    assert_eq!(row.active_key_age, "182 days");
    assert_eq!(row.access_key_last_used, UNAVAILABLE);
    assert_eq!(row.last_activity, UNAVAILABLE, "a key may be used later");
    assert_eq!(row.console_last_sign_in, "2024-06-01 00:00:00 (UTC)");

    let keys_failed = UserCredentials {
        access_keys: Err("AccessDenied".into()),
        ..read()
    };
    let row = user(listed(None), &keys_failed, at(2024, 1, 31).unwrap());
    for value in [
        &row.access_key_id,
        &row.active_key_age,
        &row.access_key_last_used,
        &row.last_activity,
    ] {
        assert_eq!(value, UNAVAILABLE);
    }
    assert_eq!(row.groups, "admins, dev");
}

#[test]
fn mfa_types_come_from_the_device_serial() {
    for (serial, kind) in [
        ("arn:aws:iam::123456789012:mfa/phone", "Virtual"),
        (
            "arn:aws:iam::123456789012:u2f/user/alice/key-ABC",
            "Security key",
        ),
        ("arn:aws:iam::123456789012:sms-mfa/alice", "SMS"),
        ("arn:aws-cn:iam::123456789012:mfa/phone", "Virtual"),
        ("GAHT12345678", "Hardware"),
    ] {
        assert_eq!(mfa_type(serial), kind, "{serial}");
    }
}

#[test]
fn role_and_group_values_are_read_or_unavailable() {
    assert_eq!(
        role_last_activity(&Ok(at(2024, 6, 1))),
        "2024-06-01 00:00:00 (UTC)"
    );
    assert_eq!(role_last_activity(&Ok(None)), "-");
    assert_eq!(role_last_activity(&Err("Throttling".into())), UNAVAILABLE);

    let read = GroupFacts {
        users: Ok(3),
        permissions: Ok(false),
    };
    assert_eq!(group_users(&read), "3");
    assert_eq!(group_permissions(&read), "Not defined");
    let read = GroupFacts {
        users: Err("AccessDenied".into()),
        permissions: Ok(true),
    };
    assert_eq!(group_users(&read), UNAVAILABLE, "never 0");
    assert_eq!(group_permissions(&read), "Defined");
    let read = GroupFacts {
        users: Ok(0),
        permissions: Err("AccessDenied".into()),
    };
    assert_eq!(group_permissions(&read), UNAVAILABLE, "never Defined");
}

#[test]
fn a_managed_policy_type_comes_from_its_owner() {
    assert_eq!(
        policy_type("arn:aws:iam::aws:policy/ReadOnlyAccess"),
        "AWS managed"
    );
    assert_eq!(
        policy_type("arn:aws:iam::aws:policy/job-function/ViewOnlyAccess"),
        "AWS managed"
    );
    assert_eq!(
        policy_type("arn:aws-cn:iam::aws:policy/ReadOnlyAccess"),
        "AWS managed"
    );
    assert_eq!(
        policy_type("arn:aws:iam::123456789012:policy/team/Deploy"),
        "Customer managed"
    );
}

#[test]
fn a_managed_policy_row_shows_get_policy_or_unavailable() {
    let arn = "arn:aws:iam::123456789012:policy/Deploy";
    let read = Ok(PolicyFacts {
        description: String::new(),
        attachments: 2,
        created: at(2024, 1, 1),
        updated: at(2024, 2, 1),
    });
    let row = managed_policy("Deploy", arn, &read);
    assert_eq!(row.policy_type, "Customer managed");
    assert_eq!(row.attached_entities, "2");
    assert_eq!(row.description, "-", "read and empty");
    assert_eq!(row.creation_time, "2024-01-01 00:00:00 (UTC)");
    assert_eq!(row.edited_time, "2024-02-01 00:00:00 (UTC)");
    assert_eq!(row.policy_arn.as_deref(), Some(arn));

    let row = managed_policy("Deploy", arn, &Err("AccessDenied".into()));
    assert_eq!(row.policy_type, "Customer managed", "known from the ARN");
    for value in [
        &row.attached_entities,
        &row.description,
        &row.creation_time,
        &row.edited_time,
    ] {
        assert_eq!(value, UNAVAILABLE);
    }
}

#[test]
fn a_role_links_to_its_switch_role_page_by_partition() {
    assert_eq!(
        switch_role_link("arn:aws:iam::123456789012:role/ops/Admin+x"),
        "https://signin.aws.amazon.com/switchrole?roleName=Admin%2Bx&account=123456789012"
    );
    assert_eq!(
        switch_role_link("arn:aws-cn:iam::123456789012:role/Admin"),
        "https://signin.amazonaws.cn/switchrole?roleName=Admin&account=123456789012"
    );
    assert_eq!(switch_role_link(""), "-");
    assert_eq!(switch_role_link("arn:other:iam::1:role/x"), "-");
}
