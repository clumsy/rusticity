//! Ctrl+L on the VPC lists: each names its selected resource (an entered
//! page first), and a related VPC resource opens in its own list, on its
//! page once the list is in. No AWS request.
use super::{elastic_ips, endpoints, internet_gateways, page, subnets};
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::vpc::{
    ElasticIp, InternetGateway, NatGateway, NetworkAcl, RouteTable, SecurityGroup, Subnet, Vpc,
    VpcEndpoint,
};

const REGION: &str = "us-east-2";

fn arn(resource: &str) -> String {
    format!("arn:aws:ec2:{REGION}:123456789012:{resource}")
}

fn app(service: Service) -> App {
    let mut app = App::new_without_client("beta".into(), Some(REGION.into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app
}

fn subnet(id: &str) -> Subnet {
    Subnet {
        subnet_id: id.into(),
        name: format!("{id}-name"),
        arn: arn(&format!("subnet/{id}")),
        ..Default::default()
    }
}

fn expected(kind: ResourceKind, id: &str, name: &str, arn: &str) -> Resource {
    Resource {
        kind,
        id: id.into(),
        name: name.into(),
        arn: arn.into(),
        region: REGION.into(),
    }
}

/// Each list with one row, and the resource Ctrl+L starts from.
fn cases() -> Vec<(App, Resource)> {
    let mut cases = Vec::new();
    let mut add = |service, seed: &dyn Fn(&mut App), resource| {
        let mut app = app(service);
        seed(&mut app);
        cases.push((app, resource));
    };
    add(
        Service::VpcVpcs,
        &|a| {
            a.vpc_state.vpcs.items = vec![Vpc {
                vpc_id: "vpc-1".into(),
                name: "main".into(),
                arn: arn("vpc/vpc-1"),
                ..Default::default()
            }]
            .into()
        },
        expected(ResourceKind::Vpc, "vpc-1", "main", &arn("vpc/vpc-1")),
    );
    add(
        Service::VpcSubnets,
        &|a| a.subnets_state.list.rows.items = vec![subnet("subnet-1")].into(),
        expected(
            ResourceKind::Subnet,
            "subnet-1",
            "subnet-1-name",
            &arn("subnet/subnet-1"),
        ),
    );
    add(
        Service::VpcSecurityGroups,
        &|a| {
            a.security_groups_state.list.rows.items = vec![SecurityGroup {
                group_id: "sg-1".into(),
                group_name: "web".into(),
                arn: arn("security-group/sg-1"),
                ..Default::default()
            }]
            .into()
        },
        // No Name tag: the group name.
        expected(
            ResourceKind::SecurityGroup,
            "sg-1",
            "web",
            &arn("security-group/sg-1"),
        ),
    );
    add(
        Service::VpcRouteTables,
        &|a| {
            a.route_tables_state.list.rows.items = vec![RouteTable {
                route_table_id: "rtb-1".into(),
                arn: arn("route-table/rtb-1"),
                ..Default::default()
            }]
            .into()
        },
        expected(
            ResourceKind::RouteTable,
            "rtb-1",
            "",
            &arn("route-table/rtb-1"),
        ),
    );
    add(
        Service::VpcNatGateways,
        &|a| {
            a.nat_gateways_state.list.rows.items = vec![NatGateway {
                nat_gateway_id: "nat-1".into(),
                name: "egress".into(),
                arn: arn("natgateway/nat-1"),
                ..Default::default()
            }]
            .into()
        },
        expected(
            ResourceKind::NatGateway,
            "nat-1",
            "egress",
            &arn("natgateway/nat-1"),
        ),
    );
    add(
        Service::VpcNetworkAcls,
        &|a| {
            a.network_acls_state.list.rows.items = vec![NetworkAcl {
                network_acl_id: "acl-1".into(),
                arn: arn("network-acl/acl-1"),
                ..Default::default()
            }]
            .into()
        },
        expected(
            ResourceKind::NetworkAcl,
            "acl-1",
            "",
            &arn("network-acl/acl-1"),
        ),
    );
    add(
        Service::VpcInternetGateways,
        &|a| {
            a.internet_gateways_state.list.rows.items = vec![InternetGateway {
                internet_gateway_id: "igw-1".into(),
                arn: arn("internet-gateway/igw-1"),
                ..Default::default()
            }]
            .into()
        },
        expected(
            ResourceKind::InternetGateway,
            "igw-1",
            "",
            &arn("internet-gateway/igw-1"),
        ),
    );
    add(
        Service::VpcEndpoints,
        &|a| {
            a.vpc_endpoints_state.list.rows.items = vec![VpcEndpoint {
                vpc_endpoint_id: "vpce-1".into(),
                arn: arn("vpc-endpoint/vpce-1"),
                ..Default::default()
            }]
            .into()
        },
        expected(
            ResourceKind::VpcEndpoint,
            "vpce-1",
            "",
            &arn("vpc-endpoint/vpce-1"),
        ),
    );
    add(
        Service::VpcElasticIps,
        &|a| {
            a.elastic_ips_state.list.rows.items = vec![ElasticIp {
                allocation_id: "eipalloc-1".into(),
                public_ip: "203.0.113.7".into(),
                arn: arn("elastic-ip/eipalloc-1"),
                ..Default::default()
            }]
            .into()
        },
        expected(
            ResourceKind::ElasticIp,
            "eipalloc-1",
            "",
            &arn("elastic-ip/eipalloc-1"),
        ),
    );
    cases
}

#[test]
fn every_vpc_list_names_its_selected_row_for_ctrl_l() {
    let cases = cases();
    assert_eq!(cases.len(), 9, "the VPC lists");
    for (mut app, resource) in cases {
        let service = app.current_service;
        assert_eq!(
            crate::finder::related::selected(&app).as_ref(),
            Some(&resource),
            "{service:?}"
        );
        assert!(crate::finder::State::related_available(&app), "{service:?}");
        // Ctrl+L starts the related read from that resource.
        let ctrl_l = KeyEvent::new(KeyCode::Char('l'), KeyModifiers::CONTROL);
        app.handle_action(handle_key(ctrl_l, app.mode).unwrap());
        assert_eq!(app.mode, Mode::ResourceFinder, "{service:?}");
        assert_eq!(
            app.resource_finder.related_source.as_ref(),
            Some(&resource),
            "{service:?}"
        );
    }
}

#[test]
fn an_entered_page_is_the_selection_not_the_list_highlight() {
    let mut app = app(Service::VpcSubnets);
    app.subnets_state.list.rows.items = vec![subnet("subnet-1"), subnet("subnet-2")].into();
    page::mark_loaded::<subnets::Tables>(&mut app);
    app.handle_action(Action::NextItem);
    app.handle_action(Action::Select);
    assert!(app.subnets_state.view.is_some());
    app.subnets_state.list.rows.selected = 0;
    let selected = crate::finder::related::selected(&app).unwrap();
    assert_eq!(selected.id, "subnet-2");

    // A VPC opened from the finder, before its list is in.
    let mut vpcs = self::app(Service::VpcVpcs);
    vpcs.vpc_state.current_vpc = Some("vpc-9".into());
    let selected = crate::finder::related::selected(&vpcs).unwrap();
    assert_eq!(
        (selected.kind, selected.id.as_str()),
        (ResourceKind::Vpc, "vpc-9")
    );
}

#[tokio::test]
async fn a_related_subnet_opens_its_page_once_the_list_is_in() {
    let mut app = app(Service::SqsQueues);
    let tabs = app.tabs.len();
    let target = Resource::from_arn(&arn("subnet/subnet-2")).unwrap();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::VpcSubnets);
    assert_eq!(app.tabs.len(), tabs + 1);
    assert_eq!(app.subnets_state.pending.as_deref(), Some("subnet-2"));

    let scope = page::scope::<subnets::Tables>(&app);
    let state = &mut app.subnets_state;
    state
        .drive(&scope, "Subnets read", async {
            Ok(vec![subnet("subnet-1"), subnet("subnet-2")])
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "Subnets read", std::future::pending())
        .await;
    page::open_pending::<subnets::Tables>(&mut app);
    let view = app.subnets_state.view.as_ref().expect("its page");
    assert_eq!(view.source.subnet_id, "subnet-2");
    assert_eq!(app.subnets_state.list.rows.items.len(), 1, "only its row");
    assert!(app.subnets_state.pending.is_none());
}

#[tokio::test]
async fn a_related_resource_that_is_gone_says_so() {
    let mut app = app(Service::SqsQueues);
    let target = Resource::from_arn(&arn("subnet/subnet-gone")).unwrap();
    crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    let scope = page::scope::<subnets::Tables>(&app);
    let state = &mut app.subnets_state;
    state
        .drive(&scope, "Subnets read", async {
            Ok(vec![subnet("subnet-1")])
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "Subnets read", std::future::pending())
        .await;
    page::open_pending::<subnets::Tables>(&mut app);
    let state = &app.subnets_state;
    assert!(state.view.is_none());
    assert_eq!(state.load_status(), ReadStatus::Failed);
    assert!(state.inventory.error().unwrap().contains("subnet-gone"));
    assert!(
        state.list.rows.items.is_empty(),
        "no other subnet stands in"
    );
}

#[tokio::test]
async fn a_related_gateway_or_endpoint_opens_its_page_once_the_list_is_in() {
    for (kind, service, id) in [
        ("internet-gateway", Service::VpcInternetGateways, "igw-2"),
        ("vpc-endpoint", Service::VpcEndpoints, "vpce-2"),
    ] {
        let mut app = app(Service::SqsQueues);
        let target = Resource::from_arn(&arn(&format!("{kind}/{id}"))).unwrap();
        let enter = crate::finder::navigation::open_resource(&mut app, target)
            .await
            .unwrap();
        assert!(!enter, "the page opens on its own once the list is in");
        assert_eq!(app.current_service, service);
        let opened = match service {
            Service::VpcInternetGateways => {
                let scope = page::scope::<internet_gateways::Tables>(&app);
                let rows = ["igw-1", "igw-2"].map(|id| InternetGateway {
                    internet_gateway_id: id.into(),
                    ..Default::default()
                });
                let state = &mut app.internet_gateways_state;
                state
                    .drive(&scope, "read", async move { Ok(rows.to_vec()) })
                    .await;
                tokio::task::yield_now().await;
                state.drive(&scope, "read", std::future::pending()).await;
                page::open_pending::<internet_gateways::Tables>(&mut app);
                let view = app.internet_gateways_state.view.as_ref();
                view.map(|v| v.source.internet_gateway_id.clone())
            }
            _ => {
                let scope = page::scope::<endpoints::Tables>(&app);
                let rows = ["vpce-1", "vpce-2"].map(|id| VpcEndpoint {
                    vpc_endpoint_id: id.into(),
                    ..Default::default()
                });
                let state = &mut app.vpc_endpoints_state;
                state
                    .drive(&scope, "read", async move { Ok(rows.to_vec()) })
                    .await;
                tokio::task::yield_now().await;
                state.drive(&scope, "read", std::future::pending()).await;
                page::open_pending::<endpoints::Tables>(&mut app);
                let view = app.vpc_endpoints_state.view.as_ref();
                view.map(|v| v.source.vpc_endpoint_id.clone())
            }
        };
        assert_eq!(opened.as_deref(), Some(id), "{service:?}");
    }
}

#[tokio::test]
async fn a_related_elastic_ip_opens_its_page_once_the_list_is_in() {
    let mut app = app(Service::SqsQueues);
    let target = Resource::from_arn(&arn("elastic-ip/eipalloc-2")).unwrap();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::VpcElasticIps);
    let scope = page::scope::<elastic_ips::Tables>(&app);
    let rows = ["eipalloc-1", "eipalloc-2"].map(|id| ElasticIp {
        allocation_id: id.into(),
        ..Default::default()
    });
    let state = &mut app.elastic_ips_state;
    state
        .drive(&scope, "read", async move { Ok(rows.to_vec()) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, "read", std::future::pending()).await;
    page::open_pending::<elastic_ips::Tables>(&mut app);
    let view = app.elastic_ips_state.view.as_ref().expect("its page");
    assert_eq!(view.source.allocation_id, "eipalloc-2");
}

#[test]
fn only_vpc_resources_with_a_page_can_be_bookmarked() {
    for (app, resource) in cases() {
        let page = crate::finder::navigation::has_detail(resource.kind);
        assert_eq!(
            crate::bookmarks::available(&app),
            page,
            "{:?}",
            resource.kind
        );
    }
}
