// SPDX-License-Identifier: GPL-3.0-only
//! The TCP ports the network scan tries, most useful first.
//!
//! Provenance: these lists were written for Shellglow from the IANA Service Name and Transport Protocol Port
//! Number Registry (system ports 1-1023 and registered ports) and from the services commonly found on home,
//! office and data-centre networks. They are not taken from any scanner's port-frequency data file (nmap's
//! `nmap-services` is under its own licence and is not used), so they are GPL-3.0-only like the rest of
//! Shellglow. See ADR 0030.

/// The quick list: 100 ports with the services met most often.
pub const FAST: [u16; 100] = [
    80, 443, 22, 21, 23, 25, 53, 110, 143, 445, 139, 135, 3389, 8080, 8443, 3306, 5432, 1433, 1521,
    5900, //
    111, 2049, 993, 995, 587, 465, 389, 636, 88, 464, 631, 9100, 515, 548, 554, 873, 902, 1080, 3128,
    8000, //
    8008, 8081, 8888, 9000, 9090, 10000, 5000, 3000, 6379, 11211, 27017, 9200, 5601, 5672, 15672,
    1883, //
    8883, 2375, 2376, 2379, 6443, 10250, 2181, 9092, 5060, 5222, 1723, 1194, 179, 113, 119, 6667,
    6000, //
    5901, 5985, 5986, 3268, 3690, 9418, 4369, 7001, 7070, 8006, 8009, 8086, 8088, 9091, 9443, 4443,
    5357, //
    2222, 8291, 8728, 3260, 32400, 49152, 2000, 2082, 2083, 514,
];

/// Registered ports added to [`FAST`] for the regular list, before the system ports fill it up to 1000.
pub const MORE: &[u16] = &[
    1025, 1026, 1027, 1028, 1029, 1030, 1099, 1110, 1158, 1241, 1311, 1352, 1434, 1500, 1501, 1533,
    1720, //
    1755, 1801, 1863, 1900, 2001, 2003, 2048, 2100, 2121, 2161, 2301, 2381, 2401, 2483, 2484, 2525,
    2598, //
    2638, 2809, 2947, 3001, 3050, 3052, 3071, 3205, 3299, 3333, 3351, 3478, 3493, 3632, 3689, 3780,
    3784, //
    4000, 4001, 4040, 4045, 4064, 4190, 4333, 4444, 4500, 4567, 4662, 4711, 4730, 4786, 4848, 4899,
    5001, //
    5002, 5003, 5009, 5050, 5051, 5061, 5080, 5190, 5269, 5280, 5400, 5431, 5433, 5500, 5555, 5560,
    5631, //
    5666, 5667, 5800, 5902, 5903, 5938, 5984, 5999, 6001, 6002, 6346, 6514, 6543, 6566, 6646, 6660,
    6661, //
    6665, 6666, 6668, 6669, 6697, 6789, 7000, 7002, 7071, 7077, 7199, 7474, 7547, 7777, 7878, 8001,
    8002, //
    8003, 8010, 8020, 8042, 8060, 8069, 8082, 8083, 8084, 8085, 8087, 8089, 8090, 8091, 8096, 8123,
    8139, //
    8161, 8181, 8200, 8222, 8300, 8333, 8400, 8444, 8500, 8530, 8531, 8545, 8554, 8649, 8761, 8800,
    8834, //
    8880, 8899, 8983, 9001, 9002, 9030, 9042, 9043, 9050, 9051, 9080, 9093, 9094, 9099, 9101, 9102,
    9103, //
    9160, 9191, 9300, 9389, 9415, 9500, 9600, 9800, 9876, 9943, 9998, 9999, 10001, 10050, 10051,
    10080, //
    10443, 11111, 12345, 13720, 16992, 16993, 17500, 18080, 19999, 20000, 25565, 26257, 27018, 28017, //
    30000, 31337, 32768, 33060, 37777, 44818, 47001, 49153, 49154, 49155, 49156, 49157, 50000, 50070, //
    54321, 55555, 60000, 61616,
];

/// How many ports the regular list holds.
pub const REGULAR_COUNT: usize = 1000;

/// The regular list: [`FAST`], then [`MORE`], then the IANA system ports from 1 upward until there are 1000.
pub fn regular() -> Vec<u16> {
    let mut seen = std::collections::BTreeSet::new();
    let mut all = Vec::with_capacity(REGULAR_COUNT);
    let candidates = FAST.iter().chain(MORE).copied().chain(1..1024);
    for port in candidates {
        if all.len() == REGULAR_COUNT {
            break;
        }
        if seen.insert(port) {
            all.push(port);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_lists_hold_what_they_say() {
        assert_eq!(FAST.iter().collect::<BTreeSet<_>>().len(), 100, "no port twice in the quick list");
        assert!(!FAST.contains(&0) && !MORE.contains(&0));
        let regular = regular();
        assert_eq!(regular.len(), 1000);
        assert_eq!(regular.iter().collect::<BTreeSet<_>>().len(), 1000, "no port twice");
        assert_eq!(regular.get(..100), Some(&FAST[..]), "the quick ones first");
        assert!(MORE.iter().all(|p| regular.contains(p)), "every registered port added is in");
        assert!(regular.contains(&1) && regular.contains(&700), "system ports fill it up");
    }
}
