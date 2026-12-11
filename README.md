# Rusticity - Terminal UI for AWS

[![Crate Badge]][Crate] [![License Badge]][License] [![CI Badge]][CI] [![Built With Ratatui]][Ratatui]

[Crate]: https://crates.io/crates/rusticity
[License]: ./LICENSE
[CI]: https://github.com/clumsy/rusticity/actions/workflows/build.yml
[Ratatui]: https://ratatui.rs/

[Crate Badge]: https://img.shields.io/crates/v/rusticity?logo=rust&style=flat-square&color=E05D44
[License Badge]: https://img.shields.io/crates/l/rusticity?style=flat-square&color=1370D3
[CI Badge]: https://img.shields.io/github/actions/workflow/status/clumsy/rusticity/build.yml?branch=main&style=flat-square&logo=github
[Built With Ratatui]: https://img.shields.io/badge/Built_With_Ratatui-000?logo=ratatui&logoColor=fff&style=flat-square

A snappy terminal UI for AWS written in 🦀 Rust, inspired by 🧬 Helix editor.

> ⚠️ **Early Development**: Rusticity is in active development. Expect breaking changes, bugs, and evolving features. Use at your own risk and please report any issues you encounter!

## Features

- 📟 Terminal UI using Ratatui
- ⌨️ Helix-like keybindings with Normal and Insert modes
- 🪟 Multi-pane support
- 🏗️ Modular architecture with separate crates:
  - `rusticity-core`: AWS SDK integration
  - `rusticity-term`: Terminal UI components
  - `rusticity`: Main binary

## Supported Services

- 📜 **ACM**: Read-only certificate inventory (domain, status, type, in use, renewal eligibility, key algorithm, validity dates); Enter opens a certificate page with its details (status, failure reason, additional names, renewal status, key and signature algorithms, serial number, issuer and dates) and the Domains (validation status, renewal status and CNAME record; validation method in preferences), Associated resources and Tags tabs, read at once; certificates can be bookmarked; no certificate bodies or private keys
- 🌐 **API Gateway**: REST APIs, HTTP APIs, and WebSocket APIs, with the security policy and API status of each REST API
- 🧠 **Bedrock**: Foundation models of the Region (name, ID, provider, input and output modalities, streaming, inference types, customizations, lifecycle) with a page per model (Details in console order, Pricing from the rate card of its public offer, and Access: authorization, entitlement, Region availability and agreement)
- 📊 **CloudWatch Logs**: Log groups, log streams, log events; the log groups list reads 50 groups at a time (`Log groups (50+)` while more remain), and moving past the last group read reads the next 50; Enter in the filter lists log groups by name prefix (in its case), from the first page, and Enter on an empty filter lists every group again
- 🔍 **CloudWatch Logs Insights**: Query and analyze logs; the log group search offers the groups read before whose names hold the text, in any case, and reads up to 50 more whose names start with it, in its case, as you type (with no text, the first 50 of the account)
- 🚨 **CloudWatch Alarms**: View alarms with metrics graphs
- 🛤️ **CloudTrail**: Event history with resource details; `Ctrl+T` on any list or page with a selected resource opens its Event history in a new tab, in the Region that records it (US East (N. Virginia) for IAM and Route 53, its own Region for a bucket). CloudTrail keeps whichever name a caller passed (an ID, a name, an ARN or a queue URL), so the history merges one lookup per name its service API takes, newest first, each event once; a Name tag or key alias is never one
- ☁️ **CloudFormation**: Stacks, resources, outputs, parameters, templates
- 🌍 **CloudFront**: Distributions of the account (ID, description, domain name, alternate domain names, origins, status and last modified, Deploying while a change goes out; ARN, price class, HTTP version, IPv6, custom SSL certificate, web ACL and staging in preferences), by ID. CloudFront is global: every Region lists the same distributions, and console links and CLI commands name no Region
- 🧾 **Config**: `Ctrl+G` on any list or page with a selected resource AWS Config can record opens its configuration events in a new tab (capture time, event, and how many configuration and relationship changes since the event before; Enter on an event lists each change), newest first, a page at a time, in the Region whose Config records it (its own, US East (N. Virginia) for Route 53 and public ECR repositories, the Region in use for IAM); moving past the last event read reads more. A resource Config has no record of in that Region says so
- 🖥️ **EC2**: Instances with read-only details (status and alarms, monitoring, security rules, networking, storage, tags); read-only load balancers (listeners, network mapping, resource map, security, monitoring, attributes, tags), which open from their ARN in the finder, Resource Explorer and related resources and can be bookmarked, and target groups (targets, monitoring, health checks, attributes, tags)
- 🗄️ **DynamoDB**: Tables with an item explorer (scan/query), indexes, global tables, backups, monitoring, settings and tags
- 📦 **ECR**: Elastic Container Registry (public and private repositories)
- 🚢 **ECS**: Clusters of the Region (services, pending and running tasks, container instances, CloudWatch monitoring and default capacity provider strategy); Enter opens a cluster page with its overview (status, monitoring, container instances, draining and active services, pending and running tasks) and the Services, Tasks (those with desired status Running), Infrastructure (capacity providers and container instances; `f`/`F` switches) and Tags tabs, each read on its own; clusters can be bookmarked
- 📂 **EFS**: Elastic File System — file systems with detail view and tags
- ☸ **EKS**: Clusters of the Region (ARN, API server endpoint, status, Kubernetes version, support period of that version, upgrade policy, created, certificate authority, provider, EKS Auto Mode, VPC, authentication mode, control plane scaling tier and location); Enter opens a cluster page with its cluster info (status, version and support period, endpoint and its access, OpenID Connect provider, IAM role, platform version, networking) and the Compute (node groups and Fargate profiles; `f`/`F` switches), Add-ons, Access, Update history and Tags tabs, each read on its own; clusters can be bookmarked
- ⚡ **EventBridge**: Read-only event buses, rules per bus, and rule details (event pattern or schedule, targets, monitoring, tags)
- 🗄️ **FSx**: File systems (Windows, Lustre, ONTAP, OpenZFS) — list with customizable columns
- 👤 **IAM**: Users with their groups, MFA, access keys, console access and last activity; roles, whose Last activity is read only while its column is shown (one read a role); user groups with their members and permissions. Enter opens a user, role or group page: Permissions (a user's include those of its groups), Groups, Users, Trust relationships, Tags and Last accessed (the Access Advisor report), each read on its own; Enter on a policy opens its document. A value that could not be read shows Unavailable
- 🔑 **KMS**: Managed keys with read-only metadata, aliases, rotation status, policy and tags
- λ **Lambda**: Functions, versions, aliases, layers, applications, and monitoring
- 🛢️ **RDS**: Databases — read-only DB instance inventory with customizable metadata, maintenance, recommendations and monitoring columns
- 🔎 **Resource Explorer**: Read-only resource search in a view of the Region (the default view, or one chosen from the View dropdown): the query (keywords and filters such as `service:ec2 tag:none`) and the console query templates, with identifier, service, resource type, Region, owner account, application and tags. A query of filters only lists up to 10,000 resources; one with keywords returns up to 1,000. `Enter` opens a result in its Rusticity view in a new tab (in the Region of the result), as a finder result opens; a resource type with no view only expands its row, which says so, and `→` expands any row. `Ctrl+O` opens the console search with the same query and view
- 🧭 **Route 53**: Hosted zones of the account, the same from every Region (type, created by, record count, description, ID and tier); Enter opens a zone page with its details (description, type, name servers of a public zone, record count, tier, Change History, public DNS fallback of a private zone) and the Records (name, type, alias, value or alias target, TTL, health check, evaluate target health and record ID; routing policy and differentiator in preferences) and Hosted zone tags tabs, each read on its own; zones can be bookmarked, and their console links and CLI commands name no Region
- 🪣 **S3**: Buckets and objects with navigation, and read-only bucket properties (tags, default encryption, server access logging, EventBridge, transfer acceleration, Object Lock, requester pays, static website hosting)
- 🔐 **Secrets Manager**: Secret metadata inventory and secret details (configuration, rotation, replication, versions, tags), with no secret values
- 🔀 **Step Functions**: State machines and Standard-workflow execution metadata (no execution input/output)
- 📣 **SNS**: Topics; Enter opens a topic page with its details (display name and owner) and the Subscriptions, Access policy, Encryption and Tags tabs, the subscriptions read on their own and the topic attributes and tags read at once
- 📬 **SQS**: Queues with monitoring and Lambda triggers; the list reads one page (the page size) at a time, and Enter in the filter lists queues by name prefix
- 🧰 **Systems Manager**: Parameter Store parameters of the Region (name, tier, type and last modified; description, version, last modified user, data type and KMS key ID in preferences), by name, with no parameter values; Enter opens a parameter page with its Overview (description, tier, type, data type, KMS key ID, version, last modified, last modified user, ARN, allowed pattern and policies) and its Tags, read at once (the value and its History, which holds every value, are never read); parameters can be bookmarked, and `Ctrl+L` on a SecureString parameter shows the KMS key that encrypts it (an alias is read with KMS DescribeKey and names the key)
- 🌐 **VPC**: Read-only VPC inventory with IPv4/IPv6 CIDRs, default status, tenancy, owner and customizable columns; VPC details (details pane, CIDRs and tags) via Enter, finder and bookmarks; read-only subnets (state, CIDRs, available IPv4 addresses, Availability Zone and network border group, route table, internet access (Yes when the route table routes to an internet gateway), network ACL, automated internet firewall connectivity type, auto-assign settings) with a details page per subnet (Route table, Network ACL with inbound and outbound rules, and Tags), route tables (explicit subnet and edge associations, main, VPC, owner) with a details page per table (Routes, Subnet associations with explicit and implicit subnets, Edge associations, and Tags), internet gateways (attachment state, VPC, owner), Elastic IP addresses (allocation, reverse DNS record, associated instance, private address, association, network interface owner, network border group) with a details page per address (Summary and Tags), NAT gateways (zonal and regional, connectivity type, state and message, primary addresses and network interface, VPC, subnet, created and deleted times) with a details page per gateway (Secondary IPv4 addresses and Tags), network ACLs (associated subnets, default, VPC, inbound and outbound rule counts, owner) with a details page per ACL (Inbound rules and Outbound rules in evaluation order, Subnet associations, and Tags) and security groups (ID, name, VPC, description, owner, inbound and outbound rule counts), with a details page per group (Inbound rules and Outbound rules with type, protocol, port range and source or destination, and Tags), and VPC endpoints (VPC, service name, endpoint type, status, creation time). `Ctrl+L` on any of these lists or pages shows the resources it names (a VPC: its subnets, route tables, network ACLs, security groups, gateways and endpoints; a subnet: its VPC, route table and network ACL), and each opens in its own list or page; subnets, route tables, Elastic IP addresses, NAT gateways, network ACLs and security groups can also be bookmarked

**Want to see support for another AWS service?** [Request it here](../../issues/new?template=feature_request.md) or upvote existing requests!

## Architecture

Inspired by Helix editor (https://github.com/helix-editor/helix), the project is split into:

- **rusticity-core**: Core AWS functionality (SDK clients, API calls, data models)
- **rusticity-term**: Terminal UI layer (event handling, keymaps, rendering, pane management)
- **rusticity**: Main application binary

## Installation

### From crates.io

```bash
cargo install rusticity
```

### From source

```bash
git clone https://github.com/clumsy/rusticity.git
cd rusticity
cargo install --path rusticity
```

## Configuration

Configure AWS credentials using standard AWS methods:

```bash
# Using environment variables
export AWS_DEFAULT_REGION=your-region
export AWS_PROFILE=your-profile
export AWS_ACCESS_KEY_ID=your-key
export AWS_SECRET_ACCESS_KEY=your-secret

# Or use AWS CLI configuration
aws configure
```

## Column Customization

Customize column names by adding a `[columns]` section to `~/.config/rusticity/config.toml`:

```toml
[columns.lambda.function]
name = "Function Name"
description = "Description"

[columns.cw.group]
log_group = "Log Group"
stored_bytes = "Storage"
```

## Usage

```bash
# Run the application
rusticity

# With specific AWS profile and region
AWS_PROFILE=your-profile AWS_DEFAULT_REGION=your-region rusticity
```

Use the status bar for shortcuts available in the current view, and press `?`
for keyboard help. When a table is wider than the screen, `Shift+Left` and
`Shift+Right` scroll its columns; the first column stays, and `«`/`»` mark
hidden columns. The text typed in a filter shows black on yellow wherever it
appears in the rows the filter kept, in any case, in every table and picker
(a Resource Explorer query, which its rows need not contain, marks nothing).
A table filter also takes `column:value` terms for any of its columns, hidden
ones included, named as Preferences shows them, in any case: `type:cname`,
`runtime:python architecture:arm64`, or
`web ttl (seconds):300` for text in any column and a TTL of 300. Each term keeps
the rows whose cell in that column holds its value, and marks it there only; a
value runs to the next term, so it may hold spaces, and text that names no
column is matched as typed, colons included. Where Enter sends the filter to
AWS, it sends only the text outside the terms: the name prefix of SQS queues
and of CloudWatch Logs log groups, and the event name of CloudTrail Event history, whose terms filter the rows
read; Resource Explorer queries and Logs Insights send the text as typed. Press `Space`, then `f` to find resources across services,
or `Ctrl+L` on a resource to explore related resources where supported
(the status bar shows `^l related` only there). `Ctrl+T` on a resource
opens its CloudTrail Event history in a new tab, and `Ctrl+G` its AWS Config
timeline (the status bar shows `^t/^g history` where both are there).
Press `Ctrl+Y` in a service view or on a focused finder result to copy a read-only AWS CLI
command for your active profile and Region; it is never executed automatically.
Commands are quoted for POSIX shells (sh/bash/zsh). They contain no credentials;
the selected profile must be available wherever you paste them.
Press `Ctrl+E` from any service view or focused finder result to open a separate
**CLI output** tab for the current view's supported read-only command. Tables use
collection commands scoped to their entered parent, not the highlighted row.
Detail views and finder results use resource-specific commands. Local text filters,
column selection and page position are not reproduced; server-side query keys,
indexes, parent scope and supported time ranges are preserved. Views requiring
multiple APIs or an unavailable report ID show an explicit unsupported message;
so does the Event history of a resource looked up by more than one name.
The command is shown at the top. `[`/`]` switches tabs, arrows scroll, `Ctrl+U/Ctrl+D` page,
`y` copies output,
`Ctrl+Y` copies the command, `Ctrl+R` reruns it, and `Ctrl+W`/Esc closes/cancels.
Reads can finish in the background while you use other tabs. AWS CLI v2 must be on
PATH with credentials for the active profile. Execution is limited to 30 seconds
and 1 MiB of stdout, uses no shell, and shows unsupported targets or failed reads
explicitly. Output tabs are not saved in sessions; their in-memory results may
contain sensitive AWS metadata and are discarded on close or AWS context change.

Press `p` in a table for its preferences. `Sort by` lists the visible columns;
Space on a column sorts by it, and Space again flips the direction. Every list
starts in a fixed order (by name for most lists, newest first for stacks, file
systems, Lambda functions and events), and `Sort by` marks the column in effect;
CloudTrail events stay newest first and S3 buckets keep their tree. On IAM
pages the Permissions policies, Groups, group Users, Tags and Last accessed
tables sort the same way; Last accessed starts with the latest use.

## Regions and tabs

Each tab reads in its own Region. `Space`, then `r`, moves only the current tab
to another Region with the same sign-in. A finder result or bookmark in another
Region opens in a new tab in that Region. The profile (`Space`, then `p`) is
shared by all tabs: switching it signs in once and keeps every tab in its
Region. Once tabs are in more than one Region, the tab bar shows each Region
after its tab. Sessions save the Region of every tab.

`Space`, then `b` or `t`, opens the tab picker, which lists every tab with its
Region. Every popup picker (service, tab, Region, profile and session) shares
one focus model: the list has focus first, typing or `i` moves focus to the
filter, Enter or Esc in the filter returns to the list, arrows, Enter and
`Ctrl+D`/`Ctrl+U` (page) act only on the list, Ctrl and Alt chords never type
into the filter, and the filter keeps rows whose text holds every typed word
in any case (`ec2 west`, `cloudwatch logs`). A picker whose rows do not fit
shows a scrollbar on its right border. In the tab picker, Enter opens the
tab and Esc closes the picker. Ctrl and Alt chords never type into a table
filter, the log events filter or the Insights query either; AltGr characters
(`@`, `{`) still type.

## Loading and freshness

Tab-owned asynchronous loading currently covers ACM certificates and their pages, API Gateway (APIs and
their routes or resources), Bedrock foundation models, CloudFormation stacks, CloudFront distributions, EKS clusters and their pages, CloudTrail event history,
CloudWatch Logs log groups, CloudWatch alarms and their charts, EC2 (instances, load balancers, target
groups and their details), ECR repositories, ECS clusters and their pages, EFS and FSx file systems and their
detail tabs, EventBridge, the IAM users, roles and user groups lists and their pages, KMS, RDS, S3 buckets, Secrets Manager, SNS topics and their pages, Step
Functions, VPC (VPCs, subnets, route tables, internet gateways, Elastic IPs,
NAT gateways, network ACLs, security groups, endpoints), Resource Explorer, Route 53 hosted zones and their pages, Lambda (functions with their versions,
aliases and metrics, and applications), SQS queues and their detail tabs, Systems Manager parameters and their pages, the
DynamoDB tables list, and CLI output. The indicator to the right of each tab is a spinner while loading, `✓`
after a successful read (including an empty result), or `!` after a failure.
Indicators use the same text color as their tab label, including on the selected
background. Filters and table headers remain visible while loading; the table body
shows `Loading…` instead of old rows. Nothing moves while a view reads again: the
columns keep their widths, a title holds `(_)` in place of its count, and the
version stays on the right of the status bar. Elapsed time and cancellation hints
appear in the status bar's message area. Switching or opening another tab does not cancel the
originating tab's read. Closing its tab,
explicit cancellation, a superseding refresh, or a change of that tab's Region
or the profile does.
Refresh immediately removes old results; a failed read shows an error, not cached
data. Successful empty collections and filters hiding all rows have distinct
messages. Recognized permission and expired-credential errors include recovery
guidance; retries remain manual with `Ctrl+R`. The checkmark means the latest
request completed, not that AWS is continuously live. The header shows when the
view on screen was read (`Last read: 2026-12-03 18:20:53 (UTC)`) instead of a clock,
and `____-__-__ __:__:__` while a read runs, after it fails, or in a view not yet
on this lifecycle. Other service readers have
not yet been migrated to this loading lifecycle.

## Resource bookmarks

`Ctrl+B` toggles a bookmark for the selected resource (or the supported parent
resource in a nested view), only when it has a dedicated resource view. It also
works on a selected finder result. The status bar shows the shortcut only for
eligible selections. Unsupported references cannot be bookmarked
until dedicated views exist. `Space`,
then `k`, opens the bookmark picker: `i`/Tab filters, arrows select, Right/Left
show/hide the identity, Enter opens, Delete removes, and `Ctrl+R` reloads the file.

Bookmarks store only identity metadata plus profile, Region, and an account guard
in `~/.rusticity/bookmarks.json`. Opening explicitly uses the saved profile/Region
and verifies the account before resolving the exact ID/ARN and entering its
resource view in a new tab. It never uses a display-name filter as the destination.
It does not restore resource contents or nested-tab state. Unsupported resources
are refused; failed or missing resources do not delete their bookmarks. No
credentials, secret values, or AWS mutations are involved in saving bookmarks.

## Development

The project uses a Cargo workspace with three crates:

```
rusticity/
├── rusticity-core/    # Core AWS SDK integration
├── rusticity-term/    # Terminal UI components
└── rusticity/         # Main binary
```

### Setup

Requires **Rust 1.94.1 or newer** (the AWS SDK minimum). External dependency versions
are centralized in the workspace `Cargo.toml`; `Cargo.lock` is tracked for reproducible builds.

```bash
# Clone and build using the checked-in dependency resolution
cargo build --locked

# Run tests (also installs git hooks automatically)
cargo test --workspace --locked
```

Git hooks will automatically check formatting and linting before commits.

### Run

```bash
# Run the application
cargo run

# With specific AWS profile and region
AWS_PROFILE=your-profile AWS_DEFAULT_REGION=your-region cargo run
```

### Testing

`cargo test` runs all checks including formatting, linting, and tests:

```bash
cargo test  # Runs fmt check, clippy, and all tests
```

## License

Apache-2.0
