//! 仅供角色卡外部资源解析使用。每次请求都检查实际解析地址。
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
#[derive(Debug)]
pub(crate) struct ResolvedHttpTarget {
    pub(crate) host: String,
    pub(crate) addresses: Vec<std::net::SocketAddr>,
}

/// 解析并校验公开 HTTP(S) 目标:拒绝 localhost/私网/元数据地址(SSRF 防护)。
/// 供搜索端点与角色卡资源代理共用。
pub(crate) async fn resolve_public_http_url(raw: &str) -> Result<ResolvedHttpTarget, String> {
    // 补回 url crate 原错(如 invalid port / relative URL 等具体成因);其 Display
    // 不回显完整 URL,无泄露风险
    let url = reqwest::Url::parse(raw).map_err(|e| format!("搜索端点 URL 无效({e})"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("搜索端点仅允许 http/https".into());
    }
    let host = url.host_str().ok_or("搜索端点缺少主机")?;
    if host.eq_ignore_ascii_case("localhost")
        || host.eq_ignore_ascii_case("metadata.google.internal")
    {
        return Err("搜索端点指向受保护地址".into());
    }
    let port = url.port_or_known_default().ok_or("搜索端点端口无效")?;
    let resolved: Vec<_> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| format!("解析搜索端点失败: {e}"))?
        .collect();
    if resolved.is_empty() {
        return Err("搜索端点未解析到地址".into());
    }
    if resolved.iter().any(|address| !is_public_ip(address.ip())) {
        return Err("搜索端点解析到受保护地址".into());
    }
    Ok(ResolvedHttpTarget {
        host: host.to_string(),
        addresses: resolved,
    })
}

/// IPv4 特殊用途段(IANA 特殊用途地址注册表)。
///
/// 判定语义是**白名单**:默认拒绝,只有不落在任何特殊段里的地址才被当作公网单播。
/// 旧实现是黑名单枚举(`is_private` / `is_loopback` / `octets()[0] >= 224` / ...),
/// 漏掉了 `100.64.0.0/10`(CGNAT)、`192.0.0.0/24`、`198.18.0.0/15` 等段,它们会被
/// 误判为公网并放行到 DNS 解析后的连接阶段(计划 3.5 / 遗留 T4)。
const IPV4_SPECIAL: &[(Ipv4Addr, u8)] = &[
    (Ipv4Addr::new(0, 0, 0, 0), 8),       // 本网络
    (Ipv4Addr::new(10, 0, 0, 0), 8),      // 私有
    (Ipv4Addr::new(100, 64, 0, 0), 10),   // 运营商级 NAT 共享地址空间
    (Ipv4Addr::new(127, 0, 0, 0), 8),     // 环回
    (Ipv4Addr::new(169, 254, 0, 0), 16),  // 链路本地(含云元数据 169.254.169.254)
    (Ipv4Addr::new(172, 16, 0, 0), 12),   // 私有
    (Ipv4Addr::new(192, 0, 0, 0), 24),    // IETF 协议分配
    (Ipv4Addr::new(192, 0, 2, 0), 24),    // TEST-NET-1
    (Ipv4Addr::new(192, 88, 99, 0), 24),  // 6to4 中继任播(已废弃)
    (Ipv4Addr::new(192, 168, 0, 0), 16),  // 私有
    (Ipv4Addr::new(198, 18, 0, 0), 15),   // 网络设备基准测试
    (Ipv4Addr::new(198, 51, 100, 0), 24), // TEST-NET-2
    (Ipv4Addr::new(203, 0, 113, 0), 24),  // TEST-NET-3
    (Ipv4Addr::new(224, 0, 0, 0), 4),     // 组播
    (Ipv4Addr::new(240, 0, 0, 0), 4),     // 保留(含 255.255.255.255 广播)
];

/// IPv6 特殊用途段。与 IPv4 同一口径:命中即拒绝。
const IPV6_SPECIAL: &[(Ipv6Addr, u8)] = &[
    // 未指定 / 环回 / 已废弃的 IPv4 兼容地址,三者都在 `::/96` 内
    (Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0, 0), 96),
    (Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0, 0), 96), // NAT64 翻译前缀
    (Ipv6Addr::new(0x64, 0xff9b, 1, 0, 0, 0, 0, 0), 48), // 本地 NAT64 前缀(RFC 8215)
    (Ipv6Addr::new(0x100, 0, 0, 0, 0, 0, 0, 0), 64),     // 丢弃前缀
    (Ipv6Addr::new(0x100, 0, 0, 1, 0, 0, 0, 0), 64),     // Dummy IPv6 Prefix
    (Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 23),    // IETF 协议分配(含 Teredo)
    (Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32), // 文档段
    (Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16),    // 6to4(内嵌 IPv4,可指向私网)
    (Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0), 20),    // 文档段(RFC 9637)
    (Ipv6Addr::new(0x5f00, 0, 0, 0, 0, 0, 0, 0), 16),    // SRv6 SID 空间
    (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), 7),     // 唯一本地
    (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), 10),    // 链路本地
    (Ipv6Addr::new(0xff00, 0, 0, 0, 0, 0, 0, 0), 8),     // 组播
];

/// `ip` 是否落在 `base/prefix` 内(prefix 已由常量表保证 ≤ 32)。
fn in_v4_range(ip: Ipv4Addr, base: Ipv4Addr, prefix: u8) -> bool {
    // prefix=0 时 `u32::MAX << 32` 在 debug 下会 panic,单独短路
    if prefix == 0 {
        return true;
    }
    let mask = u32::MAX << (32 - prefix);
    (u32::from(ip) & mask) == (u32::from(base) & mask)
}

/// `ip` 是否落在 `base/prefix` 内(按字节比较整字节部分,余位按掩码比较)。
fn in_v6_range(ip: Ipv6Addr, base: Ipv6Addr, prefix: u8) -> bool {
    let ip_bytes = ip.octets();
    let base_bytes = base.octets();
    let full = (prefix / 8) as usize;
    if ip_bytes[..full] != base_bytes[..full] {
        return false;
    }
    let rem = prefix % 8;
    if rem == 0 {
        return true;
    }
    let mask = 0xffu8 << (8 - rem);
    (ip_bytes[full] & mask) == (base_bytes[full] & mask)
}

pub(crate) fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !IPV4_SPECIAL
            .iter()
            .any(|(base, prefix)| in_v4_range(v4, *base, *prefix)),
        IpAddr::V6(v6) => {
            // IPv4-mapped(`::ffff:0:0/96`)递归按 IPv4 判定:否则 `::ffff:100.64.0.1`
            // 这类地址会绕开 IPv4 特殊段表
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(mapped));
            }
            !IPV6_SPECIAL
                .iter()
                .any(|(base, prefix)| in_v6_range(v6, *base, *prefix))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn resource_policy_rejects_local_and_metadata_without_network_request() {
        for url in [
            "http://127.0.0.1:3001/search",
            "http://169.254.169.254/latest/meta-data/",
            "file:///etc/passwd",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:169.254.169.254]/",
        ] {
            assert!(resolve_public_http_url(url).await.is_err(), "应拒绝 {url}");
        }
    }

    #[test]
    fn public_ip_classifier_rejects_private_link_local_and_multicast() {
        for ip in [
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "0.0.0.0",
            "224.0.0.1",
            "fe80::1",
            "fc00::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:169.254.169.254",
        ] {
            assert!(!is_public_ip(ip.parse().unwrap()), "应拒绝 {ip}");
        }
        assert!(is_public_ip("8.8.8.8".parse().unwrap()));
    }
}
