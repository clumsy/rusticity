//! The keys every VPC detail page shares (see `super::page`), run against
//! each page: a new page is covered by adding one line. No AWS request.
use super::page::{self, Page};
use super::{elastic_ips, nat_gateways, network_acls, route_tables, security_groups, subnets};
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rusticity_core::vpc::{ElasticIp, NatGateway, NetworkAcl, RouteTable, SecurityGroup, Subnet};

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn tab<P: Page>(app: &App) -> usize {
    P::state(app).view.as_ref().unwrap().tabs().1
}

fn second<P: Page>(app: &App) -> Option<usize> {
    P::state(app).view.as_ref().unwrap().tables().map(|t| t.1)
}

/// The list with rows `b` and `a`, then the shared keys on it and on the
/// page of `a`, which sorts first.
fn shares_the_page_keys<P: Page>(service: Service, row: fn(&str) -> P::Row) {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    P::state_mut(&mut app).list.rows.items = vec![row("b"), row("a")].into();
    page::mark_loaded::<P>(&mut app);
    let name = P::TITLE;

    press(&mut app, KeyCode::Enter);
    let view = P::state(&app).view.as_ref().expect(name);
    let id = P::id(&view.source).to_string();
    assert!(id.ends_with('a'), "{name}: Enter opens the selected row");
    assert_eq!(page::breadcrumb::<P>(&app), ["VPC", P::TITLE, id.as_str()]);
    assert!(
        page::console_url::<P>(&app).ends_with(&format!("#{}{id}", P::CONSOLE_PAGE)),
        "{name}"
    );
    assert!(matches!(
        P::state(&app).load_status(),
        ReadStatus::Loading { .. }
    ));

    // Tab walks every tab and wraps; Shift+Tab walks back.
    let count = P::state(&app).view.as_ref().unwrap().tabs().0.len();
    for step in 1..=count {
        press(&mut app, KeyCode::Tab);
        assert_eq!(tab::<P>(&app), step % count, "{name}: Tab {step}");
    }
    press(&mut app, KeyCode::BackTab);
    assert_eq!(tab::<P>(&app), count - 1, "{name}: Shift+Tab wraps");
    press(&mut app, KeyCode::Tab);

    // f and F move along a second ribbon and do nothing on other tabs.
    for step in 0..count {
        match second::<P>(&app) {
            Some(first) => {
                press(&mut app, KeyCode::Char('f'));
                assert_ne!(second::<P>(&app), Some(first), "{name}: f on tab {step}");
                press(&mut app, KeyCode::Char('F'));
                assert_eq!(second::<P>(&app), Some(first), "{name}: F on tab {step}");
            }
            None => {
                press(&mut app, KeyCode::Char('f'));
                assert_eq!(tab::<P>(&app), step, "{name}: f leaves tab {step}");
            }
        }
        press(&mut app, KeyCode::Tab);
    }

    // Esc cancels the running read and stays; Esc again goes back.
    press(&mut app, KeyCode::Esc);
    assert!(P::state(&app).view.is_some(), "{name}: first Esc cancels");
    assert_eq!(P::state(&app).load_status(), ReadStatus::Failed);
    press(&mut app, KeyCode::Esc);
    assert!(
        P::state(&app).view.is_none(),
        "{name}: second Esc goes back"
    );
    assert_eq!(P::state(&app).list.rows.items.len(), 2, "{name}");
    assert_eq!(page::breadcrumb::<P>(&app), ["VPC", P::TITLE]);
}

fn arn(kind: &str, id: &str) -> String {
    format!("arn:aws:ec2:us-east-2:123456789012:{kind}/{id}")
}

#[test]
fn every_vpc_page_shares_the_same_keys() {
    shares_the_page_keys::<route_tables::Tables>(Service::VpcRouteTables, |id| RouteTable {
        route_table_id: format!("rtb-{id}"),
        arn: arn("route-table", id),
        ..Default::default()
    });
    shares_the_page_keys::<nat_gateways::Tables>(Service::VpcNatGateways, |id| NatGateway {
        nat_gateway_id: format!("nat-{id}"),
        arn: arn("natgateway", id),
        ..Default::default()
    });
    shares_the_page_keys::<subnets::Tables>(Service::VpcSubnets, |id| Subnet {
        subnet_id: format!("subnet-{id}"),
        arn: arn("subnet", id),
        ..Default::default()
    });
    shares_the_page_keys::<network_acls::Tables>(Service::VpcNetworkAcls, |id| NetworkAcl {
        network_acl_id: format!("acl-{id}"),
        arn: arn("network-acl", id),
        ..Default::default()
    });
    shares_the_page_keys::<security_groups::Tables>(Service::VpcSecurityGroups, |id| {
        SecurityGroup {
            group_id: format!("sg-{id}"),
            arn: arn("security-group", id),
            ..Default::default()
        }
    });
    // One tab: Tab and Shift+Tab stay on it.
    shares_the_page_keys::<elastic_ips::Tables>(Service::VpcElasticIps, |id| ElasticIp {
        public_ip: if id == "a" { "10.0.0.1" } else { "10.0.0.2" }.into(),
        allocation_id: format!("eipalloc-{id}"),
        arn: arn("elastic-ip", id),
        ..Default::default()
    });
}

/// The bytes of a poll of `P`, never run.
fn poll_size<P: Page>(app: &mut App) -> usize {
    std::mem::size_of_val(&page::poll::<P>(app))
}

/// The list and page reads are boxed: a page's poll stays small however
/// large its SDK futures are, so the tab poll that awaits every service's
/// poll does not grow with each new one.
#[test]
fn a_page_poll_stays_small_whatever_its_reads_hold() {
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("us-east-2".into()),
    ));
    let sizes = [
        poll_size::<subnets::Tables>(&mut app),
        poll_size::<crate::acm::Tables>(&mut app),
        poll_size::<crate::cloudfront::Tables>(&mut app),
        poll_size::<crate::cognito::Tables>(&mut app),
        poll_size::<crate::elasticache::Tables>(&mut app),
        poll_size::<crate::kinesis::Tables>(&mut app),
        poll_size::<crate::codepipeline::Tables>(&mut app),
        poll_size::<crate::ebs::Tables>(&mut app),
        poll_size::<crate::ami::Tables>(&mut app),
        poll_size::<crate::snapshots::Tables>(&mut app),
        poll_size::<crate::rds::snapshots::Tables>(&mut app),
        poll_size::<crate::codebuild::Tables>(&mut app),
        poll_size::<crate::firehose::Tables>(&mut app),
        poll_size::<crate::opensearch::Tables>(&mut app),
        poll_size::<crate::athena::Tables>(&mut app),
        poll_size::<crate::glue::Tables>(&mut app),
        poll_size::<crate::redshift::Tables>(&mut app),
        poll_size::<crate::ses::Tables>(&mut app),
        poll_size::<crate::sagemaker::Tables>(&mut app),
        poll_size::<crate::hyperpod::Tables>(&mut app),
        poll_size::<crate::organizations::Tables>(&mut app),
        poll_size::<crate::codecommit::Tables>(&mut app),
        poll_size::<crate::msk::Tables>(&mut app),
        poll_size::<crate::emr::Tables>(&mut app),
        poll_size::<crate::mq::Tables>(&mut app),
        poll_size::<crate::apprunner::Tables>(&mut app),
        poll_size::<crate::appsync::Tables>(&mut app),
        poll_size::<crate::batch::Tables>(&mut app),
        poll_size::<crate::iam::policies::Tables>(&mut app),
        poll_size::<crate::lambda::layers::Tables>(&mut app),
        poll_size::<crate::ecs::task_definitions::Tables>(&mut app),
        poll_size::<crate::guardduty::Tables>(&mut app),
        poll_size::<crate::securityhub::Tables>(&mut app),
        poll_size::<crate::ssm::nodes::Tables>(&mut app),
        poll_size::<crate::cw::dashboards::Tables>(&mut app),
        poll_size::<crate::cw::metrics::Tables>(&mut app),
        poll_size::<crate::codeconnections::Tables>(&mut app),
        poll_size::<crate::codeartifact::Tables>(&mut app),
        poll_size::<crate::codedeploy::Tables>(&mut app),
        poll_size::<crate::waf::Tables>(&mut app),
    ];
    for size in sizes {
        assert!(size < 4096, "{sizes:?}");
    }
}
