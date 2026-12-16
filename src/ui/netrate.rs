//! Débit réseau (octets/s reçus et envoyés), relevé une fois par seconde dans un fil.
//! Windows : GetIfTable2 (cartes matérielles actives) ; ailleurs : /proc/net/dev. Rien n'est envoyé.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Les 60 dernières secondes : (reçu, envoyé) en octets/s, la plus récente à la fin.
#[derive(Clone, Default)]
pub struct NetRate { pub hist: Arc<Mutex<VecDeque<(f64, f64)>>> }

fn totals() -> Option<(u64, u64)> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t) != 0 || t.is_null() { return None; }
        let n = (*t).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), n);
        let (mut rx, mut tx) = (0u64, 0u64);
        for r in rows {
            // carte matérielle (bit 0), active (OperStatus 1), pas le bouclage (type 24)
            if r.InterfaceAndOperStatusFlags._bitfield & 1 == 0 || r.OperStatus != 1 || r.Type == 24 { continue; }
            rx += r.InOctets; tx += r.OutOctets;
        }
        FreeMibTable(t as *const _);
        Some((rx, tx))
    }
    #[cfg(not(windows))]
    { std::fs::read_to_string("/proc/net/dev").ok().map(|s| perch::worklog::comps::proc_net_dev(&s)) }
}

impl NetRate {
    pub fn start(wake: impl Fn() + Send + 'static) -> NetRate {
        let r = NetRate::default();
        let hist = r.hist.clone();
        let demo = std::env::var("PERCH_DEMO").is_ok_and(|d| d == "reseau");
        let _ = std::thread::Builder::new().name("perch-net".into()).spawn(move || {
            let mut last = totals();
            let mut k = 0f64;
            let mut was = false;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let now = totals();
                let mut s = match (last, now) { (Some(a), Some(b)) => (b.0.saturating_sub(a.0) as f64, b.1.saturating_sub(a.1) as f64), _ => (0.0, 0.0) };
                if demo { k += 1.0; s = (9_000_000.0 + 4_000_000.0 * (k * 0.7).sin() + 1_500_000.0 * (k * 2.3).cos(), 400_000.0 + 200_000.0 * (k * 1.1).sin()); }
                last = now;
                let mut h = hist.lock().unwrap();
                h.push_back(s);
                while h.len() > 60 { h.pop_front(); }
                drop(h);
                // on ne réveille l'interface que pendant (et juste après) un gros transfert
                let hot = s.0 > 1_000_000.0 || s.1 > 1_000_000.0;
                if hot || was { wake(); }
                was = hot;
            }
        });
        r
    }
    pub fn samples(&self) -> Vec<(f64, f64)> { self.hist.lock().unwrap().iter().copied().collect() }
    /// Gros transfert en cours : plus de 1,5 Mo/s sur chacune des 3 dernières secondes. (reçu ?, débit)
    pub fn busy(&self) -> Option<(bool, f64)> {
        let h = self.hist.lock().unwrap();
        if h.len() < 3 { return None; }
        let last: Vec<_> = h.iter().rev().take(3).collect();
        let down = last.iter().all(|s| s.0 > 1_500_000.0);
        let up = last.iter().all(|s| s.1 > 1_500_000.0);
        let (a, b) = *h.back()?;
        if down && a >= b { Some((true, a)) } else if up { Some((false, b)) } else if down { Some((true, a)) } else { None }
    }
}
