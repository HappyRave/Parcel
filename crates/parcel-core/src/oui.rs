use std::sync::OnceLock;

/// IEEE MA-L registry, trimmed: `AABBCC<TAB>Maker` per line, sorted (`scripts/oui.mjs`).
const OUI: &str = include_str!("../oui.tsv");

fn table() -> &'static [(u32, &'static str)] {
    static TABLE: OnceLock<Vec<(u32, &'static str)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        OUI.lines()
            .filter_map(|line| {
                let (prefix, maker) = line.split_once('\t')?;
                Some((u32::from_str_radix(prefix, 16).ok()?, maker))
            })
            .collect()
    })
}

/// A randomised ("private") address, as phones use per network: it names no maker.
#[must_use]
pub fn is_private(mac: [u8; 6]) -> bool {
    mac[0] & 0x02 != 0
}

/// The maker registered for the hardware address's first three bytes.
#[must_use]
pub fn maker(mac: [u8; 6]) -> Option<&'static str> {
    if is_private(mac) {
        return None;
    }
    let prefix = u32::from_be_bytes([0, mac[0], mac[1], mac[2]]);
    let t = table();
    t.binary_search_by_key(&prefix, |&(p, _)| p)
        .ok()
        .map(|i| t[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_complete() {
        let t = table();
        assert!(t.len() > 30_000, "{}", t.len());
        assert_eq!(t.len(), OUI.lines().count());
        assert!(t.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(t.iter().all(|(_, m)| !m.trim().is_empty()));
    }

    #[test]
    fn makers_by_prefix() {
        assert_eq!(maker([0x00, 0x00, 0x00, 1, 2, 3]), Some("Xerox"));
        assert_eq!(maker([0xB8, 0x27, 0xEB, 1, 2, 3]), Some("Raspberry Pi"));
    }

    #[test]
    fn private_addresses_have_no_maker() {
        let mac = [0x02, 0x27, 0xEB, 1, 2, 3];
        assert!(is_private(mac));
        assert_eq!(maker(mac), None);
    }
}
