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

> ⚠️ **Early Development**: expect breaking changes and bugs, and please report any you find!

Rusticity only reads from AWS. It never reads secret values, parameter values or
certificate keys.

## Installation

```bash
cargo install rusticity
```

Or from source:

```bash
git clone https://github.com/clumsy/rusticity.git
cd rusticity
cargo install --path rusticity
```

## Usage

Rusticity uses your standard AWS credentials (`aws configure`, `AWS_PROFILE`, ...):

```bash
rusticity
AWS_PROFILE=your-profile AWS_DEFAULT_REGION=your-region rusticity
```

The status bar shows the keys of the current view, and `?` shows them all. The ones
to know:

| Key | Action |
|---|---|
| `Space` `o` | Open a service |
| `Space` `f` | Find resources across services |
| `Space` `r` / `p` | Switch the tab's Region / the profile |
| `Space` `t` / `k` / `s` | Pick a tab / a bookmark / a session |
| `i` | Filter the table (`column:value` terms work too) |
| `p` | Table preferences: columns and sort |
| `Ctrl+B` | Bookmark the resource |
| `Ctrl+L` | Related resources |
| `Ctrl+T` / `Ctrl+G` | CloudTrail Event history / AWS Config timeline |
| `Ctrl+O` | Open in the AWS console |
| `Ctrl+Y` | Copy a read-only AWS CLI command |
| `Ctrl+E` | Run that command in a CLI output tab (needs AWS CLI v2) |
| `Ctrl+R` | Refresh |

## Supported Services

ACM · Amazon MQ · API Gateway · App Runner · AppSync · Athena · Batch · Bedrock · CloudFormation · CloudFront · CloudTrail · CodeArtifact · CodeBuild · CodeCommit · CodeConnections · CodeDeploy · CodePipeline ·
CloudWatch (alarms, dashboards, metrics, Logs, Logs Insights) · Cognito · Config · DynamoDB · EC2 (instances, load
balancers, target groups, Auto Scaling groups, volumes, AMIs, snapshots) · ECR · ECS · EFS · EKS · ElastiCache · EMR · EventBridge · Firehose · FSx · Glue · GuardDuty · IAM · Kinesis · KMS ·
Lambda · MSK · OpenSearch · Organizations · RDS · Redshift · Resource Explorer · Route 53 · S3 · SageMaker (endpoints, HyperPod clusters) · Secrets Manager · Security Hub · SES · SNS · SQS ·
Step Functions · Systems Manager (Parameter Store, managed nodes) · VPC · WAF

**Want another AWS service?** [Request it here](../../issues/new?template=feature_request.md) or upvote existing requests!

## Configuration

Rename columns in `~/.config/rusticity/config.toml`:

```toml
[columns.lambda.function]
name = "Function Name"
```

Bookmarks live in `~/.rusticity/bookmarks.json`. They hold only resource identity,
profile, Region and account, never credentials.

## Development

A Cargo workspace: `rusticity-core` (AWS SDK), `rusticity-term` (terminal UI) and
`rusticity` (the binary). Requires **Rust 1.94.1 or newer**.

```bash
cargo build --locked
cargo test --workspace --locked  # also runs fmt and clippy, and installs git hooks
cargo run
```

## License

Apache-2.0
