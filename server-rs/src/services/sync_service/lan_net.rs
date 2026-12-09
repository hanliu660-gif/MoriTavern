//! 局域网同步网络辅助模块：
//! 1. 真实局域网 IPv4 枚举（显式过滤 Clash/Mihomo TUN `198.18.0.0/15`、回环、链路本地等虚拟/无效地址）；
//! 2. 地址协议自动归一化（免用户手打 `http://`，兼容中文全角冒号）；
//! 3. 零配置 UDP 局域网自动发现（主机应答信标 + 客户端按网卡定向广播扫描，严禁广播配对码）。

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;
use tokio::net::UdpSocket;

pub const LAN_DISCOVERY_PORT: u16 = 57089;
const DISCOVERY_MAGIC: &str = "kedai-sync-v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanInterface {
    pub ip: Ipv4Addr,
    pub broadcast: Ipv4Addr,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredLanPeer {
    pub host_id: String,
    pub device_name: String,
    pub ip: String,
    pub port: u16,
    pub url: String,
    pub same_machine: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct DiscoveryPacket {
    magic: String,
    kind: String,
    #[serde(default)]
    nonce: String,
    #[serde(default)]
    host_id: String,
    #[serde(default)]
    device_name: String,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    ips: Vec<String>,
}

/// 判断 IPv4 是否为不可被局域网其他设备直连的虚拟/无效地址。
/// 重点排除 Clash / Mihomo / Sing-box TUN 虚拟网段 `198.18.0.0/15`（RFC 2544）。
pub fn is_unusable_lan_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_documentation()
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        || o[0] >= 240
}

/// 局域网地址优先级（越小越优先）：
/// 192.168.x.y（非 .1 常见真实 Wi-Fi/有线 DHCP）> 10.x.y.z > 172.16-31.x.y >
/// 各私网 .1（常见虚拟网卡/热点网关）> 100.64.0.0/10（Tailscale/CGNAT）> 其余单播。
pub fn lan_ipv4_priority(ip: Ipv4Addr) -> u8 {
    let o = ip.octets();
    let is_dot_one = o[3] == 1;
    if o[0] == 192 && o[1] == 168 {
        if is_dot_one {
            40
        } else {
            10
        }
    } else if o[0] == 10 {
        if is_dot_one {
            50
        } else {
            20
        }
    } else if o[0] == 172 && (16..=31).contains(&o[1]) {
        if is_dot_one {
            60
        } else {
            30
        }
    } else if o[0] == 100 && (64..=127).contains(&o[1]) {
        80
    } else {
        90
    }
}

fn default_slash24_broadcast(ip: Ipv4Addr) -> Ipv4Addr {
    let o = ip.octets();
    Ipv4Addr::new(o[0], o[1], o[2], 255)
}

#[cfg(windows)]
fn enumerate_os_interfaces() -> Vec<LanInterface> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetIpAddrTable, MIB_IPADDRROW_XP, MIB_IPADDRTABLE,
    };

    let mut size: u32 = 0;
    // 第一次调用获取所需缓冲区字节数
    unsafe {
        GetIpAddrTable(std::ptr::null_mut(), &mut size, 0);
    }
    if size == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; size as usize];
    let rc = unsafe { GetIpAddrTable(buf.as_mut_ptr() as *mut MIB_IPADDRTABLE, &mut size, 0) };
    if rc != 0 {
        return Vec::new();
    }
    let table_ptr = buf.as_ptr() as *const MIB_IPADDRTABLE;
    let count = unsafe { (*table_ptr).dwNumEntries } as usize;
    let rows_ptr = unsafe { std::ptr::addr_of!((*table_ptr).table) as *const MIB_IPADDRROW_XP };
    let header_bytes = (rows_ptr as usize).saturating_sub(buf.as_ptr() as usize);
    let max_rows = buf.len().saturating_sub(header_bytes) / std::mem::size_of::<MIB_IPADDRROW_XP>();
    let safe_count = count.min(max_rows);

    let mut out = Vec::new();
    for i in 0..safe_count {
        let row = unsafe { *rows_ptr.add(i) };
        let ip = Ipv4Addr::from(row.dwAddr.to_ne_bytes());
        if is_unusable_lan_ipv4(ip) {
            continue;
        }
        let mask = Ipv4Addr::from(row.dwMask.to_ne_bytes());
        let mask_u32 = u32::from(mask);
        let broadcast = if mask_u32 == 0 || mask_u32 == u32::MAX {
            default_slash24_broadcast(ip)
        } else {
            Ipv4Addr::from(u32::from(ip) | !mask_u32)
        };
        out.push(LanInterface { ip, broadcast });
    }
    out
}

#[cfg(unix)]
fn is_ignored_unix_iface_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "lo"
        || lower.starts_with("tun")
        || lower.starts_with("tap")
        || lower.starts_with("utun")
        || lower.starts_with("wg")
        || lower.starts_with("tailscale")
        || lower.starts_with("rmnet")
        || lower.starts_with("ccmni")
        || lower.starts_with("pdp")
        || lower.starts_with("dummy")
        || lower.starts_with("v4-rmnet")
}

#[cfg(unix)]
fn enumerate_unix_getifaddrs() -> Vec<LanInterface> {
    use std::ffi::CStr;
    let mut out = Vec::new();
    let mut ptr: *mut libc::ifaddrs = std::ptr::null_mut();
    let rc = unsafe { libc::getifaddrs(&mut ptr) };
    if rc != 0 || ptr.is_null() {
        return out;
    }
    let mut cur = ptr;
    while !cur.is_null() {
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;
        if ifa.ifa_addr.is_null() {
            continue;
        }
        let family = unsafe { (*ifa.ifa_addr).sa_family as i32 };
        if family != libc::AF_INET {
            continue;
        }
        if !ifa.ifa_name.is_null() {
            if let Ok(name) = unsafe { CStr::from_ptr(ifa.ifa_name) }.to_str() {
                if is_ignored_unix_iface_name(name) {
                    continue;
                }
            }
        }
        let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
        let ip = Ipv4Addr::from(sin.sin_addr.s_addr.to_ne_bytes());
        if is_unusable_lan_ipv4(ip) {
            continue;
        }
        let broadcast = if !ifa.ifa_netmask.is_null() {
            let msin = unsafe { &*(ifa.ifa_netmask as *const libc::sockaddr_in) };
            let mask = Ipv4Addr::from(msin.sin_addr.s_addr.to_ne_bytes());
            let mask_u32 = u32::from(mask);
            if mask_u32 == 0 || mask_u32 == u32::MAX {
                default_slash24_broadcast(ip)
            } else {
                Ipv4Addr::from(u32::from(ip) | !mask_u32)
            }
        } else {
            default_slash24_broadcast(ip)
        };
        out.push(LanInterface { ip, broadcast });
    }
    unsafe { libc::freeifaddrs(ptr) };
    out
}

#[cfg(not(windows))]
fn enumerate_os_interfaces() -> Vec<LanInterface> {
    #[cfg(unix)]
    {
        let from_ifaddrs = enumerate_unix_getifaddrs();
        if !from_ifaddrs.is_empty() {
            return from_ifaddrs;
        }
    }
    let mut ips = BTreeSet::new();
    // 1. Linux / Android：从 /proc/net/fib_trie 解析 LOCAL 接口 IPv4（兜底）
    if let Ok(text) = std::fs::read_to_string("/proc/net/fib_trie") {
        let mut last_ip: Option<Ipv4Addr> = None;
        for line in text.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("|-- ") {
                if let Ok(ip) = rest.trim().parse::<Ipv4Addr>() {
                    last_ip = Some(ip);
                    continue;
                }
            }
            if t.contains("host LOCAL") {
                if let Some(ip) = last_ip.take() {
                    if !is_unusable_lan_ipv4(ip) {
                        ips.insert(ip);
                    }
                }
            }
        }
    }
    // 2. 跨平台 UDP 路由探针补充（优先探测 RFC1918 私网目标，绕过代理 TUN）
    for target in [
        "192.168.1.1:80",
        "192.168.0.1:80",
        "192.168.3.1:80",
        "192.168.31.1:80",
        "192.168.50.1:80",
        "10.0.0.1:80",
        "172.16.0.1:80",
        "224.0.0.251:5353",
        "8.8.8.8:80",
    ] {
        if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(SocketAddr::V4(a)) = sock.local_addr() {
                    let ip = *a.ip();
                    if !is_unusable_lan_ipv4(ip) {
                        ips.insert(ip);
                    }
                }
            }
        }
    }
    ips.into_iter()
        .map(|ip| LanInterface {
            ip,
            broadcast: default_slash24_broadcast(ip),
        })
        .collect()
}

/// 枚举并按优先级排序所有可用真实局域网 IPv4 接口（已剔除 TUN `198.18.0.0/15`、回环等）。
pub fn detect_lan_interfaces() -> Vec<LanInterface> {
    let mut map: BTreeMap<Ipv4Addr, Ipv4Addr> = BTreeMap::new();
    for iface in enumerate_os_interfaces() {
        if !is_unusable_lan_ipv4(iface.ip) {
            map.entry(iface.ip).or_insert(iface.broadcast);
        }
    }
    if map.is_empty() {
        // 兜底：探测私网路由
        for target in [
            "192.168.1.1:80",
            "10.0.0.1:80",
            "172.16.0.1:80",
            "8.8.8.8:80",
        ] {
            if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
                if sock.connect(target).is_ok() {
                    if let Ok(SocketAddr::V4(a)) = sock.local_addr() {
                        let ip = *a.ip();
                        if !is_unusable_lan_ipv4(ip) {
                            map.entry(ip)
                                .or_insert_with(|| default_slash24_broadcast(ip));
                        }
                    }
                }
            }
        }
    }
    let mut list: Vec<LanInterface> = map
        .into_iter()
        .map(|(ip, broadcast)| LanInterface { ip, broadcast })
        .collect();
    list.sort_by_key(|i| (lan_ipv4_priority(i.ip), i.ip));
    list
}

/// 返回按优先级排序的全部真实局域网 IPv4 字符串列表。
pub fn detect_lan_ipv4_candidates() -> Vec<String> {
    let ips: Vec<String> = detect_lan_interfaces()
        .into_iter()
        .map(|i| i.ip.to_string())
        .collect();
    if ips.is_empty() {
        vec!["127.0.0.1".to_string()]
    } else {
        ips
    }
}

/// 探测首选真实局域网 IPv4（自动避开 Clash/Mihomo TUN `198.18.0.0/15`）。
pub fn detect_lan_ipv4() -> String {
    detect_lan_ipv4_candidates()
        .into_iter()
        .next()
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

/// 归一化同步地址：自动补全 `http://` 协议、兼容中文全角冒号/斜杠、去掉尾斜杠。
pub fn normalize_http_url(raw: &str) -> Result<String, String> {
    let replaced = raw
        .trim()
        .replace('：', ":")
        .replace('／', "/")
        .trim_end_matches('/')
        .to_string();
    if replaced.is_empty() {
        return Err("请填写对方局域网地址（例如 192.168.1.5:57081）".to_string());
    }
    if replaced
        .chars()
        .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("地址不能包含空格或换行".to_string());
    }
    let with_scheme = if replaced.starts_with("http://") || replaced.starts_with("https://") {
        replaced
    } else if replaced.contains("://") {
        return Err("仅支持 http:// 或 https:// 协议地址".to_string());
    } else {
        format!("http://{replaced}")
    };
    let after_scheme = with_scheme
        .strip_prefix("http://")
        .or_else(|| with_scheme.strip_prefix("https://"))
        .unwrap_or("");
    let host_port = after_scheme.split('/').next().unwrap_or("");
    if host_port.is_empty() || host_port.starts_with(':') {
        return Err("请填写正确的主机 IP 或域名（例如 192.168.1.5:57081）".to_string());
    }
    Ok(with_scheme)
}

/// 启动局域网 UDP 发现应答器 + 主动出站广播信标（双通道）：
/// 1. 被动监听 0.0.0.0:57089 回答 probe 请求；
/// 2. 每 700ms 通过每张真实局域网网卡主动向子网广播 announce（绝不发配对码），
///    彻底绕过 Windows 防火墙拦截入站 UDP 与 Android VPN 劫持出站广播的问题！
pub fn spawn_lan_discovery_responder(
    host_id: String,
    device_name: String,
    sync_port: u16,
    mut shutdown_rx: tokio::sync::watch::Receiver<bool>,
) {
    // 通道 A：周期性主动出站广播信标（Windows 防火墙绝不拦截出站 UDP）
    {
        let host_id_b = host_id.clone();
        let device_name_b = device_name.clone();
        let mut shutdown_b = shutdown_rx.clone();
        tokio::spawn(async move {
            let deadline = tokio::time::sleep(Duration::from_secs(600));
            tokio::pin!(deadline);
            let mut ticker = tokio::time::interval(Duration::from_millis(700));
            loop {
                tokio::select! {
                    _ = &mut deadline => break,
                    changed = shutdown_b.changed() => {
                        if changed.is_err() || *shutdown_b.borrow() {
                            break;
                        }
                    }
                    _ = ticker.tick() => {
                        let ifaces = detect_lan_interfaces();
                        let ips: Vec<String> = ifaces.iter().map(|i| i.ip.to_string()).collect();
                        let announce = DiscoveryPacket {
                            magic: DISCOVERY_MAGIC.to_string(),
                            kind: "announce".to_string(),
                            nonce: String::new(),
                            host_id: host_id_b.clone(),
                            device_name: device_name_b.clone(),
                            port: sync_port,
                            ips,
                        };
                        let Ok(payload) = serde_json::to_vec(&announce) else { continue };
                        for iface in &ifaces {
                            if let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(iface.ip, 0)).await {
                                let _ = sock.set_broadcast(true);
                                let _ = sock
                                    .send_to(&payload, SocketAddrV4::new(iface.broadcast, LAN_DISCOVERY_PORT))
                                    .await;
                                let _ = sock
                                    .send_to(&payload, SocketAddrV4::new(Ipv4Addr::BROADCAST, LAN_DISCOVERY_PORT))
                                    .await;
                            }
                        }
                    }
                }
            }
        });
    }

    // 通道 B：被动监听 0.0.0.0:57089 实时应答 probe 请求
    tokio::spawn(async move {
        let Ok(sock) =
            UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, LAN_DISCOVERY_PORT)).await
        else {
            tracing::warn!(
                port = LAN_DISCOVERY_PORT,
                "局域网自动发现 UDP 端口被占用，将通过主动广播信标通知对端"
            );
            return;
        };
        let _ = sock.set_broadcast(true);
        let mut buf = [0u8; 2048];
        let deadline = tokio::time::sleep(Duration::from_secs(600));
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = &mut deadline => break,
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
                recv = sock.recv_from(&mut buf) => {
                    let Ok((n, src)) = recv else { continue };
                    let Ok(pkt) = serde_json::from_slice::<DiscoveryPacket>(&buf[..n]) else {
                        continue;
                    };
                    if pkt.magic != DISCOVERY_MAGIC || pkt.kind != "probe" {
                        continue;
                    }
                    let reply = DiscoveryPacket {
                        magic: DISCOVERY_MAGIC.to_string(),
                        kind: "announce".to_string(),
                        nonce: pkt.nonce,
                        host_id: host_id.clone(),
                        device_name: device_name.clone(),
                        port: sync_port,
                        ips: detect_lan_ipv4_candidates(),
                    };
                    if let Ok(payload) = serde_json::to_vec(&reply) {
                        let _ = sock.send_to(&payload, src).await;
                    }
                }
            }
        }
    });
}

/// 主动扫描同一局域网内已开启同步主机的 Kedai 设备。
/// 为绕过代理 TUN 劫持全局广播，会为每张真实局域网网卡绑定独立 UDP 套接字并发往其子网广播地址。
pub async fn discover_lan_peers(
    self_host_id: Option<&str>,
    timeout_ms: u64,
) -> Vec<DiscoveredLanPeer> {
    let nonce: String = uuid::Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(8)
        .collect();
    let probe = DiscoveryPacket {
        magic: DISCOVERY_MAGIC.to_string(),
        kind: "probe".to_string(),
        nonce: nonce.clone(),
        host_id: String::new(),
        device_name: String::new(),
        port: 0,
        ips: Vec::new(),
    };
    let Ok(payload) = serde_json::to_vec(&probe) else {
        return Vec::new();
    };

    let ifaces = detect_lan_interfaces();
    let mut sockets: Vec<(UdpSocket, Vec<SocketAddr>)> = Vec::new();

    for iface in &ifaces {
        if let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(iface.ip, 0)).await {
            let _ = sock.set_broadcast(true);
            let mut targets = vec![SocketAddr::V4(SocketAddrV4::new(
                iface.broadcast,
                LAN_DISCOVERY_PORT,
            ))];
            let global_bcast =
                SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, LAN_DISCOVERY_PORT));
            if !targets.contains(&global_bcast) {
                targets.push(global_bcast);
            }
            sockets.push((sock, targets));
        }
    }

    // 额外挂一个 0.0.0.0 通用套接字，覆盖全局广播与本机回环联调
    if let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)).await {
        let _ = sock.set_broadcast(true);
        let targets = vec![
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, LAN_DISCOVERY_PORT)),
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, LAN_DISCOVERY_PORT)),
        ];
        sockets.push((sock, targets));
    }

    // 关键：同步尝试被动监听 0.0.0.0:57089，接收对端主机（尤其是开了 Windows 防火墙的电脑）每 700ms 主动出站广播的 announce 信标！
    let passive_sock =
        UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, LAN_DISCOVERY_PORT))
            .await
            .ok();
    if let Some(ref ps) = passive_sock {
        let _ = ps.set_broadcast(true);
    }

    if sockets.is_empty() && passive_sock.is_none() {
        return Vec::new();
    }

    // 首轮发送探测
    for (sock, targets) in &sockets {
        for target in targets {
            let _ = sock.send_to(&payload, target).await;
        }
    }

    let listen_dur = Duration::from_millis(timeout_ms.clamp(300, 3000));
    let (tx, mut rx) = tokio::sync::mpsc::channel::<(DiscoveryPacket, SocketAddr)>(64);

    if let Some(ps) = passive_sock {
        let tx_p = tx.clone();
        let nonce_p = nonce.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            let end = tokio::time::sleep(listen_dur);
            tokio::pin!(end);
            loop {
                tokio::select! {
                    _ = &mut end => break,
                    res = ps.recv_from(&mut buf) => {
                        let Ok((n, src)) = res else { break };
                        let Ok(pkt) = serde_json::from_slice::<DiscoveryPacket>(&buf[..n]) else {
                            continue;
                        };
                        if pkt.magic == DISCOVERY_MAGIC
                            && pkt.kind == "announce"
                            && pkt.port > 0
                            && (pkt.nonce.is_empty() || pkt.nonce == nonce_p)
                        {
                            let _ = tx_p.send((pkt, src)).await;
                        }
                    }
                }
            }
        });
    }

    for (sock, targets) in sockets {
        let tx_c = tx.clone();
        let payload_c = payload.clone();
        let nonce_c = nonce.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            let second_burst = tokio::time::sleep(Duration::from_millis(320));
            let end = tokio::time::sleep(listen_dur);
            tokio::pin!(second_burst);
            tokio::pin!(end);
            let mut sent_second = false;
            loop {
                tokio::select! {
                    _ = &mut end => break,
                    _ = &mut second_burst, if !sent_second => {
                        sent_second = true;
                        for t in &targets {
                            let _ = sock.send_to(&payload_c, t).await;
                        }
                    }
                    res = sock.recv_from(&mut buf) => {
                        let Ok((n, src)) = res else { break };
                        let Ok(pkt) = serde_json::from_slice::<DiscoveryPacket>(&buf[..n]) else {
                            continue;
                        };
                        if pkt.magic == DISCOVERY_MAGIC
                            && pkt.kind == "announce"
                            && pkt.port > 0
                            && (pkt.nonce.is_empty() || pkt.nonce == nonce_c)
                        {
                            let _ = tx_c.send((pkt, src)).await;
                        }
                    }
                }
            }
        });
    }
    drop(tx);

    let mut found: BTreeMap<String, DiscoveredLanPeer> = BTreeMap::new();
    let local_ips: BTreeSet<String> = ifaces.iter().map(|i| i.ip.to_string()).collect();

    while let Some((pkt, src)) = rx.recv().await {
        let src_ip = match src.ip() {
            IpAddr::V4(v4) if !is_unusable_lan_ipv4(v4) => Some(v4.to_string()),
            _ => None,
        };
        let fallback_ip = pkt
            .ips
            .iter()
            .find(|s| {
                s.parse::<Ipv4Addr>()
                    .ok()
                    .is_some_and(|v| !is_unusable_lan_ipv4(v))
            })
            .cloned()
            .or_else(|| match src.ip() {
                IpAddr::V4(v4) => Some(v4.to_string()),
                _ => None,
            });
        let Some(chosen_ip) = src_ip.or(fallback_ip) else {
            continue;
        };
        let key = if pkt.host_id.trim().is_empty() {
            format!("{chosen_ip}:{}", pkt.port)
        } else {
            pkt.host_id.clone()
        };
        let same_machine = self_host_id.is_some_and(|sid| !sid.is_empty() && sid == pkt.host_id)
            || chosen_ip == "127.0.0.1"
            || local_ips.contains(&chosen_ip);
        let candidate = DiscoveredLanPeer {
            host_id: pkt.host_id,
            device_name: if pkt.device_name.trim().is_empty() {
                "MoriTavern 设备".to_string()
            } else {
                pkt.device_name
            },
            url: format!("http://{chosen_ip}:{}", pkt.port),
            ip: chosen_ip,
            port: pkt.port,
            same_machine,
        };
        match found.get(&key) {
            Some(existing) if existing.ip != "127.0.0.1" => {}
            _ => {
                found.insert(key, candidate);
            }
        }
    }

    let mut peers: Vec<DiscoveredLanPeer> = found.into_values().collect();
    peers.sort_by(|a, b| {
        a.same_machine
            .cmp(&b.same_machine)
            .then_with(|| a.device_name.cmp(&b.device_name))
    });
    peers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_clash_tun_and_ranks_real_lan_first() {
        assert!(is_unusable_lan_ipv4(Ipv4Addr::new(198, 18, 0, 1)));
        assert!(is_unusable_lan_ipv4(Ipv4Addr::new(198, 19, 255, 254)));
        assert!(is_unusable_lan_ipv4(Ipv4Addr::new(127, 0, 0, 1)));
        assert!(is_unusable_lan_ipv4(Ipv4Addr::new(169, 254, 10, 5)));
        assert!(!is_unusable_lan_ipv4(Ipv4Addr::new(192, 168, 1, 28)));
        assert!(!is_unusable_lan_ipv4(Ipv4Addr::new(10, 0, 0, 12)));

        assert!(
            lan_ipv4_priority(Ipv4Addr::new(192, 168, 1, 28))
                < lan_ipv4_priority(Ipv4Addr::new(192, 168, 56, 1))
        );
        assert!(
            lan_ipv4_priority(Ipv4Addr::new(192, 168, 1, 28))
                < lan_ipv4_priority(Ipv4Addr::new(172, 20, 0, 1))
        );
        assert!(
            lan_ipv4_priority(Ipv4Addr::new(10, 0, 0, 8))
                < lan_ipv4_priority(Ipv4Addr::new(100, 64, 0, 5))
        );
    }

    #[test]
    fn normalize_http_url_adds_scheme_and_handles_fullwidth_colon() {
        assert_eq!(
            normalize_http_url("192.168.1.8:57081").unwrap(),
            "http://192.168.1.8:57081"
        );
        assert_eq!(
            normalize_http_url("192.168.1.8：57081/").unwrap(),
            "http://192.168.1.8:57081"
        );
        assert_eq!(
            normalize_http_url("https://nas.local:5006/kedai/").unwrap(),
            "https://nas.local:5006/kedai"
        );
        assert!(normalize_http_url("").is_err());
        assert!(normalize_http_url("ftp://192.168.1.8").is_err());
        assert!(normalize_http_url("192.168.1.8 57081").is_err());
    }

    #[test]
    fn detect_lan_never_returns_clash_tun_range() {
        let ip = detect_lan_ipv4();
        let parsed: Ipv4Addr = ip.parse().expect("合法 IPv4");
        assert!(
            !(parsed.octets()[0] == 198 && (parsed.octets()[1] == 18 || parsed.octets()[1] == 19)),
            "不得返回 Clash TUN 虚拟网段 IP: {ip}"
        );
    }
}
