//! The client's `settings/src/serverOrder.ts`: the rail's order.

/// `orderServerHosts`: the order somebody dragged, then every server they
/// haven't placed, as listed. A host dragged twice stays twice, as it does there.
pub fn order_server_hosts(all_hosts: &[String], server_order: &[String]) -> Vec<String> {
    let mut ordered: Vec<String> = server_order.iter().filter(|h| all_hosts.contains(h)).cloned().collect();
    for host in all_hosts {
        if !ordered.contains(host) {
            ordered.push(host.clone());
        }
    }
    ordered
}
