use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;

use crate::geo::org_name;

/// Hand-curated: brand → the registered domains it serves from.
const BRANDS: &str = include_str!("../brands.json");
/// Hand-curated: brand → network names (AS organizations, legal suffix dropped) it runs.
const NETWORKS: &str = include_str!("../networks.json");

/// The service of LAN, link-local, loopback and multicast addresses.
pub const LOCAL_NETWORK: &str = "Local network";

/// What a hostname is shown as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// Lowercase, without a trailing dot.
    pub host: String,
    /// Registered domain (`googlevideo.com`).
    pub domain: Option<String>,
    /// The brand (`YouTube`), else the registered domain.
    pub service: Option<String>,
}

/// Names remotes: hostname → registered domain (public suffix list) → brand table.
pub struct Naming {
    brands: HashMap<String, String>,
    networks: HashMap<String, String>,
    /// Brand → its home domain, the first one listed.
    homes: HashMap<String, String>,
}

fn invert(json: &str) -> HashMap<String, String> {
    let table: BTreeMap<String, Vec<String>> =
        serde_json::from_str(json).expect("brand tables are valid (checked by tests)");
    table
        .into_iter()
        .flat_map(|(brand, keys)| keys.into_iter().map(move |k| (k, brand.clone())))
        .collect()
}

fn homes(json: &str) -> HashMap<String, String> {
    let table: BTreeMap<String, Vec<String>> =
        serde_json::from_str(json).expect("brand tables are valid (checked by tests)");
    table
        .into_iter()
        .filter_map(|(brand, domains)| Some((brand, domains.into_iter().next()?)))
        .collect()
}

impl Default for Naming {
    fn default() -> Self {
        Self {
            brands: invert(BRANDS),
            networks: invert(NETWORKS),
            homes: homes(BRANDS),
        }
    }
}

/// LAN-side: private, link-local, loopback, multicast, broadcast (not carrier-grade NAT).
#[must_use]
pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_unspecified()
        }
        IpAddr::V6(v6) => {
            let head = v6.segments()[0];
            v6.is_loopback()
                || v6.is_multicast()
                || v6.is_unspecified()
                || head & 0xffc0 == 0xfe80
                || head & 0xfe00 == 0xfc00
        }
    }
}

impl Naming {
    #[must_use]
    pub fn name(&self, hostname: &str) -> Named {
        let host = hostname.trim_end_matches('.').to_ascii_lowercase();
        let domain = psl::domain_str(&host).map(str::to_owned);
        // Hosting suffixes (`github.io`, `cloudfront.net`) make every customer its own domain;
        // the brand then sits on the suffix.
        let brand = domain
            .as_deref()
            .and_then(|d| self.brands.get(d))
            .or_else(|| psl::suffix_str(&host).and_then(|s| self.brands.get(s)));
        let service = brand.or(domain.as_ref()).cloned();
        Named {
            host,
            domain,
            service,
        }
    }

    /// The domain whose favicon stands for a service: a brand's home domain, else the service
    /// itself when it is a registered domain. `None` for network names and the local network.
    #[must_use]
    pub fn icon_domain(&self, service: &str) -> Option<String> {
        if let Some(home) = self.homes.get(service) {
            return Some(home.clone());
        }
        (psl::domain_str(service) == Some(service)).then(|| service.to_owned())
    }

    /// The service of an address with no hostname: "Local network" for LAN-side addresses, else
    /// whoever runs its network (`org` is the AS organization), through the network table.
    #[must_use]
    pub fn bare_ip(&self, ip: IpAddr, org: Option<&str>) -> Option<String> {
        if is_local(ip) {
            return Some(LOCAL_NETWORK.to_owned());
        }
        let name = org_name(org?);
        Some(self.networks.get(&name).cloned().unwrap_or(name))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn service(host: &str) -> Option<String> {
        Naming::default().name(host).service
    }

    #[test]
    fn brands_name_their_domains() {
        assert_eq!(
            service("rr2---sn-u125g5-5w.googlevideo.com").as_deref(),
            Some("YouTube")
        );
        assert_eq!(
            service("github.githubassets.com").as_deref(),
            Some("GitHub")
        );
        assert_eq!(service("api.anthropic.com").as_deref(), Some("Anthropic"));
    }

    #[test]
    fn brands_on_hosting_suffixes_name_their_customers() {
        let named = Naming::default().name("someone.github.io");
        assert_eq!(named.domain.as_deref(), Some("someone.github.io"));
        assert_eq!(named.service.as_deref(), Some("GitHub"));
        assert_eq!(service("a1.akadns.net").as_deref(), Some("Akamai"));
    }

    #[test]
    fn unbranded_hosts_fall_back_to_the_registered_domain() {
        let named = Naming::default().name("Cdn.Example.CO.UK.");
        assert_eq!(named.host, "cdn.example.co.uk");
        assert_eq!(named.domain.as_deref(), Some("example.co.uk"));
        assert_eq!(named.service.as_deref(), Some("example.co.uk"));
    }

    #[test]
    fn single_labels_have_no_domain() {
        assert_eq!(Naming::default().name("localhost").domain, None);
    }

    #[test]
    fn icons_come_from_the_brand_home_else_the_domain() {
        let naming = Naming::default();
        let icon = |s: &str| naming.icon_domain(s);
        assert_eq!(icon("YouTube").as_deref(), Some("youtube.com"));
        assert_eq!(icon("Steam").as_deref(), Some("steampowered.com"));
        assert_eq!(icon("Amazon").as_deref(), Some("amazon.com"));
        assert_eq!(icon("example.co.uk").as_deref(), Some("example.co.uk"));
        assert_eq!(icon(LOCAL_NETWORK), None);
        assert_eq!(icon("Some Network"), None);
        assert_eq!(icon("203.0.113.7"), None);
    }

    #[test]
    fn lan_side_addresses_are_the_local_network() {
        let naming = Naming::default();
        for ip in [
            "192.168.1.89",
            "10.20.0.1",
            "172.16.0.5",
            "127.0.0.1",
            "169.254.3.4",
            "224.0.0.251",
            "255.255.255.255",
            "fe80::eea:14ff:fe19:a229",
            "fd12:3456::1",
            "ff02::fb",
            "::1",
        ] {
            assert_eq!(
                naming.bare_ip(ip.parse().unwrap(), None).as_deref(),
                Some(LOCAL_NETWORK),
                "{ip}"
            );
        }
    }

    #[test]
    fn bare_ips_are_named_by_network_through_the_table() {
        let naming = Naming::default();
        let ip: IpAddr = "203.0.113.7".parse().unwrap();
        assert_eq!(naming.bare_ip(ip, None), None);
        assert_eq!(
            naming.bare_ip(ip, Some("Amazon.com, Inc.")).as_deref(),
            Some("Amazon")
        );
        assert_eq!(
            naming.bare_ip(ip, Some("Facebook, Inc.")).as_deref(),
            Some("Meta")
        );
        assert_eq!(
            naming.bare_ip(ip, Some("Hetzner Online GmbH")).as_deref(),
            Some("Hetzner")
        );
        assert_eq!(
            naming.bare_ip(ip, Some("Telenet BV")).as_deref(),
            Some("Telenet")
        );
        assert_eq!(
            naming
                .bare_ip("100.64.0.1".parse().unwrap(), Some("Telenet BV"))
                .as_deref(),
            Some("Telenet"),
            "carrier-grade NAT is the ISP, not the LAN"
        );
    }

    #[test]
    fn network_table_is_well_formed() {
        let brands: BTreeMap<String, Vec<String>> = serde_json::from_str(BRANDS).unwrap();
        let table: BTreeMap<String, Vec<String>> = serde_json::from_str(NETWORKS).unwrap();
        let mut seen = HashSet::new();
        for (brand, names) in &table {
            assert!(brands.contains_key(brand), "{brand} is not in brands.json");
            assert!(!names.is_empty(), "{brand} has no networks");
            for n in names {
                assert!(seen.insert(n.as_str()), "{n} is listed twice");
                assert_eq!(
                    &org_name(n),
                    n,
                    "{n} ({brand}) must be a cleaned network name"
                );
                assert_ne!(n, brand, "{n} needs no alias");
            }
        }
    }

    #[test]
    fn brand_table_is_well_formed() {
        let table: BTreeMap<String, Vec<String>> = serde_json::from_str(BRANDS).unwrap();
        let mut seen = HashSet::new();
        for (brand, domains) in &table {
            assert!(!brand.trim().is_empty());
            assert!(!domains.is_empty(), "{brand} has no domains");
            assert!(
                domains[1..].is_sorted(),
                "{brand}: the home domain comes first, then the rest sorted"
            );
            for d in domains {
                assert!(seen.insert(d.as_str()), "{d} is listed twice");
                assert!(
                    psl::domain_str(d) == Some(d.as_str())
                        || psl::suffix_str(d) == Some(d.as_str()),
                    "{d} ({brand}) must be a registered domain or a public suffix, lowercase"
                );
            }
        }
        assert!(seen.len() >= 800, "only {} domains", seen.len());
    }
}
