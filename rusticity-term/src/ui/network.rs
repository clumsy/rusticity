//! The network of a resource as Details fields: VPC, subnets and security
//! groups, labeled as the console labels them on that page and joined with
//! `, ` the one way. An empty value stays empty.

/// The console's default label of each field.
pub const VPC: &str = "VPC";
pub const SUBNETS: &str = "Subnets";
pub const SECURITY_GROUPS: &str = "Security groups";

/// Values joined the one way.
pub fn join(values: &[String]) -> String {
    values.join(", ")
}

/// The parts of a network a page shows, in console order: VPC, subnets,
/// security groups. A part not given is not a field of the page.
#[derive(Default)]
pub struct Network<'a> {
    vpc: Option<(&'static str, &'a str)>,
    subnets: Option<(&'static str, &'a [String])>,
    groups: Option<(&'static str, &'a [String])>,
}

impl<'a> Network<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn vpc(self, id: &'a str) -> Self {
        self.vpc_labeled(VPC, id)
    }

    pub fn vpc_labeled(mut self, label: &'static str, id: &'a str) -> Self {
        self.vpc = Some((label, id));
        self
    }

    pub fn subnets(self, ids: &'a [String]) -> Self {
        self.subnets_labeled(SUBNETS, ids)
    }

    pub fn subnets_labeled(mut self, label: &'static str, ids: &'a [String]) -> Self {
        self.subnets = Some((label, ids));
        self
    }

    pub fn security_groups(self, ids: &'a [String]) -> Self {
        self.security_groups_labeled(SECURITY_GROUPS, ids)
    }

    pub fn security_groups_labeled(mut self, label: &'static str, ids: &'a [String]) -> Self {
        self.groups = Some((label, ids));
        self
    }

    /// The fields to show, label and value.
    pub fn fields(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        if let Some((label, id)) = self.vpc {
            out.push((label, id.to_string()));
        }
        if let Some((label, ids)) = self.subnets {
            out.push((label, join(ids)));
        }
        if let Some((label, ids)) = self.groups {
            out.push((label, join(ids)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn the_network_reads_in_console_order_with_default_labels() {
        let (subnets, groups) = (ids(&["subnet-1", "subnet-2"]), ids(&["sg-1"]));
        let fields = Network::new()
            .vpc("vpc-1")
            .subnets(&subnets)
            .security_groups(&groups)
            .fields();
        assert_eq!(
            fields,
            vec![
                ("VPC", "vpc-1".to_string()),
                ("Subnets", "subnet-1, subnet-2".to_string()),
                ("Security groups", "sg-1".to_string()),
            ]
        );
    }

    #[test]
    fn a_label_can_be_passed_and_an_empty_value_stays_empty() {
        let none: Vec<String> = Vec::new();
        let fields = Network::new()
            .vpc_labeled("VPC ID", "")
            .security_groups_labeled("VPC security groups", &none)
            .fields();
        assert_eq!(
            fields,
            vec![
                ("VPC ID", String::new()),
                ("VPC security groups", String::new())
            ]
        );
    }
}
