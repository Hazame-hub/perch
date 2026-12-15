//! Charge du processeur et mémoire utilisée.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats { pub cpu: f32, pub ram: f32, pub ram_used_gb: f32, pub ram_total_gb: f32 }

/// À appeler ~1 fois par seconde : le % processeur est calculé entre deux appels.
#[derive(Default)]
pub struct Sampler { #[allow(dead_code)] prev: Option<(u64, u64)> }
impl Sampler {
    pub fn sample(&mut self) -> Option<Stats> {
        #[cfg(windows)] { win::sample(&mut self.prev) }
        #[cfg(not(windows))] { None }
    }
}

/// % d'occupation entre deux relevés (inactif, total) cumulés.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn cpu_between(prev: (u64, u64), now: (u64, u64)) -> f32 {
    let (di, dt) = (now.0.saturating_sub(prev.0), now.1.saturating_sub(prev.1));
    if dt == 0 { 0.0 } else { (1.0 - di as f32 / dt as f32).clamp(0.0, 1.0) * 100.0 }
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::GetSystemTimes;

    fn ft(f: FILETIME) -> u64 { (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64 }

    pub fn sample(prev: &mut Option<(u64, u64)>) -> Option<Stats> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY : trois FILETIME locaux.
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        let now = (ft(idle), ft(kernel) + ft(user)); // noyau inclut l'inactif
        let cpu = prev.map_or(0.0, |p| cpu_between(p, now));
        *prev = Some(now);
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY : dwLength renseigné.
        unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
        const GB: f32 = 1024.0 * 1024.0 * 1024.0;
        let used = m.ullTotalPhys.saturating_sub(m.ullAvailPhys);
        let ram = if m.ullTotalPhys > 0 { used as f32 / m.ullTotalPhys as f32 * 100.0 } else { m.dwMemoryLoad as f32 };
        Some(Stats { cpu, ram, ram_used_gb: used as f32 / GB, ram_total_gb: m.ullTotalPhys as f32 / GB })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cpu() { assert_eq!(super::cpu_between((100, 200), (150, 400)), 75.0); assert_eq!(super::cpu_between((1, 1), (1, 1)), 0.0); }
}
