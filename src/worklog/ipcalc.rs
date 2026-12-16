//! Calculatrice IP / sous-réseau du lanceur : « 10.0.0.5/24 », « 10.0.0.5 255.255.255.0 », « 2001:db8::1/64 ».
//! Tout est local : aucun accès réseau.
use std::net::{Ipv4Addr, Ipv6Addr};

/// Une ligne de résultat : libellé, valeur (copiable).
pub type Row = (&'static str, String);

#[derive(Debug, Clone, PartialEq)]
pub struct Calc {
    /// « IPv4 · /24 · privée » par exemple.
    pub title: String,
    pub rows: Vec<Row>,
}

/// Reconnaît une adresse (avec préfixe ou masque facultatif) ; None si la saisie n'en est pas une.
pub fn parse(q: &str) -> Option<Calc> {
    let q = q.trim();
    if q.is_empty() { return None; }
    let mut parts = q.split(|c: char| c.is_whitespace() || c == '/').filter(|s| !s.is_empty());
    let addr = parts.next()?;
    let rest = parts.next();
    if parts.next().is_some() { return None; }
    if let Ok(a) = addr.parse::<Ipv4Addr>() {
        let prefix = match rest {
            None => 32,
            Some(r) => match r.parse::<u8>() {
                Ok(p) if p <= 32 && !r.contains('.') => p,
                _ => mask_prefix(r.parse::<Ipv4Addr>().ok()?)?,
            },
        };
        return Some(v4(a, prefix));
    }
    if addr.contains(':') && let Ok(a) = addr.parse::<Ipv6Addr>() {
        let prefix = match rest { None => 128, Some(r) => r.parse::<u8>().ok().filter(|p| *p <= 128)? };
        return Some(v6(a, prefix));
    }
    None
}

/// 255.255.255.0 → 24 ; None si le masque n'est pas contigu.
fn mask_prefix(m: Ipv4Addr) -> Option<u8> {
    let v = u32::from(m);
    let p = v.leading_ones();
    if v.checked_shl(p).unwrap_or(0) != 0 { return None; }
    Some(p as u8)
}

fn kind4(a: Ipv4Addr) -> &'static str {
    if a.is_loopback() { "bouclage" }
    else if a.is_private() { "privée" }
    else if a.is_link_local() { "lien local" }
    else if a.is_multicast() { "multidiffusion" }
    else if a.octets()[0] == 100 && (a.octets()[1] & 0xC0) == 64 { "CGNAT" }
    else if a.is_unspecified() || a.is_broadcast() || a.is_documentation() { "réservée" }
    else { "publique" }
}

fn group(n: u128) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 { out.push(' '); }
        out.push(c);
    }
    out
}

fn v4(a: Ipv4Addr, p: u8) -> Calc {
    let ip = u32::from(a);
    let mask = if p == 0 { 0 } else { u32::MAX << (32 - p) };
    let net = ip & mask;
    let bc = net | !mask;
    let (first, last, hosts): (u32, u32, u64) = match p {
        32 => (ip, ip, 1),
        31 => (net, bc, 2), // RFC 3021 : lien point à point, pas d'adresse de diffusion
        _ => (net + 1, bc - 1, (1u64 << (32 - p)) - 2),
    };
    let wild = !mask;
    let ip4 = Ipv4Addr::from;
    let mut rows: Vec<Row> = vec![
        ("Réseau", format!("{}/{p}", ip4(net))),
        ("Masque", ip4(mask).to_string()),
        ("Masque inverse", ip4(wild).to_string()),
    ];
    if p <= 30 { rows.push(("Diffusion", ip4(bc).to_string())); }
    rows.push(("Hôtes", format!("{} – {}", ip4(first), ip4(last))));
    rows.push(("Nombre d'hôtes", group(hosts as u128)));
    if p < 32 { rows.push(("Adresse dans le réseau", format!("n° {}", ip - net))); }
    rows.push(("Binaire", ip4(ip).octets().iter().map(|o| format!("{o:08b}")).collect::<Vec<_>>().join(".")));
    Calc { title: format!("IPv4 · /{p} · {}", kind4(a)), rows }
}

fn kind6(a: Ipv6Addr) -> &'static str {
    let s = a.segments();
    if a.is_loopback() { "bouclage" }
    else if a.is_unspecified() { "non spécifiée" }
    else if a.is_multicast() { "multidiffusion" }
    else if (s[0] & 0xffc0) == 0xfe80 { "lien local" }
    else if (s[0] & 0xfe00) == 0xfc00 { "unique locale (ULA)" }
    else if s[0] == 0x2001 && s[1] == 0x0db8 { "documentation" }
    else if a.to_ipv4_mapped().is_some() { "IPv4 mappée" }
    else { "globale" }
}

fn v6(a: Ipv6Addr, p: u8) -> Calc {
    let ip = u128::from(a);
    let mask = if p == 0 { 0 } else { u128::MAX << (128 - p) };
    let net = ip & mask;
    let last = net | !mask;
    let ip6 = Ipv6Addr::from;
    let count = if p == 0 { "2^128".to_string() } else if 128 - p as u32 > 64 { format!("2^{}", 128 - p as u32) } else { group(1u128 << (128 - p)) };
    let mut rows: Vec<Row> = vec![
        ("Réseau", format!("{}/{p}", ip6(net))),
        ("Première", ip6(net).to_string()),
        ("Dernière", ip6(last).to_string()),
        ("Adresses", count),
        ("Forme longue", ip6(ip).segments().iter().map(|s| format!("{s:04x}")).collect::<Vec<_>>().join(":")),
    ];
    if p < 64 && p % 4 == 0 {
        // nombre de /64 dans le préfixe (utile pour découper un /48 ou un /56)
        rows.push(("Sous-réseaux /64", group(1u128 << (64 - p))));
    }
    Calc { title: format!("IPv6 · /{p} · {}", kind6(a)), rows }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn get(c: &Calc, k: &str) -> String { c.rows.iter().find(|r| r.0 == k).map(|r| r.1.clone()).unwrap_or_default() }

    #[test]
    fn ipv4_cidr() {
        let c = parse("192.168.1.130/26").unwrap();
        assert_eq!(get(&c, "Réseau"), "192.168.1.128/26");
        assert_eq!(get(&c, "Masque"), "255.255.255.192");
        assert_eq!(get(&c, "Masque inverse"), "0.0.0.63");
        assert_eq!(get(&c, "Diffusion"), "192.168.1.191");
        assert_eq!(get(&c, "Hôtes"), "192.168.1.129 – 192.168.1.190");
        assert_eq!(get(&c, "Nombre d'hôtes"), "62");
        assert!(c.title.contains("privée"));
    }
    #[test]
    fn ipv4_mask_and_edges() {
        let c = parse("10.1.2.3 255.255.0.0").unwrap();
        assert_eq!(get(&c, "Réseau"), "10.1.0.0/16");
        assert_eq!(get(&c, "Nombre d'hôtes"), "65 534");
        assert!(parse("10.1.2.3 255.0.255.0").is_none());
        let c = parse("10.0.0.0/31").unwrap();
        assert_eq!(get(&c, "Nombre d'hôtes"), "2");
        assert_eq!(get(&c, "Diffusion"), "");
        let c = parse("8.8.8.8").unwrap();
        assert!(c.title.contains("/32") && c.title.contains("publique"));
        let c = parse("0.0.0.0/0").unwrap();
        assert_eq!(get(&c, "Nombre d'hôtes"), "4 294 967 294");
        assert!(parse("10.0.0.1/33").is_none());
        assert!(parse("git status").is_none());
        assert!(parse("1.2.3").is_none());
    }
    #[test]
    fn ipv6() {
        let c = parse("2001:db8:abcd:12::1/64").unwrap();
        assert_eq!(get(&c, "Réseau"), "2001:db8:abcd:12::/64");
        assert_eq!(get(&c, "Dernière"), "2001:db8:abcd:12:ffff:ffff:ffff:ffff");
        assert_eq!(get(&c, "Adresses"), "18 446 744 073 709 551 616");
        let c = parse("fd00::/48").unwrap();
        assert_eq!(get(&c, "Sous-réseaux /64"), "65 536");
        assert!(c.title.contains("ULA"));
        assert!(parse("fe80::1/129").is_none());
    }
}
