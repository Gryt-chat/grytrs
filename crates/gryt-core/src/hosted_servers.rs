//! The client's `hostedServers.ts`: the servers this app hosts, behind the rail.

use crate::invites::normalize_host;

const MY_SERVERS: &str = "my-servers";

/// `hostedServerAt`: which hosted server is behind a rail entry, matched on its
/// loopback address. `server_urls` are the hosted servers' addresses, in order.
pub fn hosted_server_at(host: &str, server_urls: &[Option<&str>]) -> Option<usize> {
    if host.is_empty() {
        return None;
    }
    server_urls.iter().position(|url| url.is_some_and(|u| !u.is_empty() && normalize_host(u) == host))
}

/// `manageServerTab`: the settings tab for My servers, brought to one server's card.
pub fn manage_server_tab(id: &str) -> String {
    format!("{MY_SERVERS}/{id}")
}

/// `serverToManage`: which server a settings tab asks My servers to show, if any.
pub fn server_to_manage(tab: &str) -> Option<&str> {
    let mut parts = tab.split('/');
    let destination = parts.next()?;
    let id = parts.next().filter(|id| !id.is_empty())?;
    (destination == MY_SERVERS).then_some(id)
}
