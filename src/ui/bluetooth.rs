//! Appareils Bluetooth (casques, souris…) : connexion, déconnexion et batterie quand Windows la connaît.
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub struct Device { pub id: String, pub name: String, pub connected: bool, pub battery: Option<u8> }

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Event { Connected(Device), Disconnected(Device) }

pub struct Bluetooth { st: Arc<Mutex<(Vec<Device>, Vec<Event>)>> }
impl Bluetooth {
    /// Relit les appareils appairés toutes les ~5 s dans un fil ; `wake` à chaque changement.
    pub fn start(wake: impl Fn() + Send + 'static) -> Bluetooth {
        let st = Arc::new(Mutex::new((Vec::new(), Vec::new())));
        #[cfg(windows)] win::spawn(st.clone(), wake);
        #[cfg(not(windows))] { let _ = wake; }
        Bluetooth { st }
    }
    #[allow(dead_code)]
    pub fn devices(&self) -> Vec<Device> { self.st.lock().unwrap().0.clone() }
    /// Événements depuis le dernier appel (pastille « Casque connecté · 80 % »).
    pub fn take(&self) -> Vec<Event> { std::mem::take(&mut self.st.lock().unwrap().1) }
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Compare deux relevés : appareils qui viennent de se connecter ou de se déconnecter.
pub fn diff(before: &[Device], after: &[Device]) -> Vec<Event> {
    let mut ev = Vec::new();
    for d in after {
        let was = before.iter().find(|b| b.id == d.id).is_some_and(|b| b.connected);
        if d.connected && !was { ev.push(Event::Connected(d.clone())); }
        if !d.connected && was { ev.push(Event::Disconnected(d.clone())); }
    }
    ev
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::core::{GUID, HSTRING, IInspectable, Interface};
    use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
    use windows::Foundation::Collections::{IIterable, IMapView};
    use windows::Foundation::IPropertyValue;

    const CLASSIC: &str = "{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}";
    const BLE: &str = "{bb7bb05e-5972-42b5-94fc-76eaa7084d49}";
    const CONNECTED: &str = "System.Devices.Aep.IsConnected";
    const CONTAINER: &str = "System.Devices.Aep.ContainerId";
    // DEVPKEY_Bluetooth_Battery : octet 0–100, exposé par certains pilotes sur le nœud Device
    const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";

    pub fn spawn(st: Arc<Mutex<(Vec<Device>, Vec<Event>)>>, wake: impl Fn() + Send + 'static) {
        let _ = std::thread::Builder::new().name("perch-bt".into()).spawn(move || {
            unsafe {
                use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut first = true;
            loop {
                if let Ok(now) = scan() {
                    let ev = if first { Vec::new() } else { diff(&st.lock().unwrap().0, &now) };
                    first = false;
                    let fire = !ev.is_empty();
                    { let mut g = st.lock().unwrap(); g.0 = now; g.1.extend(ev); }
                    if fire { wake(); }
                }
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
        });
    }

    fn props(names: &[&str]) -> IIterable<HSTRING> {
        names.iter().map(|n| HSTRING::from(*n)).collect::<Vec<_>>().into()
    }

    fn value(p: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<IPropertyValue> {
        p.Lookup(&HSTRING::from(key)).ok()?.cast::<IPropertyValue>().ok()
    }

    /// Appareils appairés (classique + BLE), fusionnés par conteneur (un casque expose souvent les deux).
    fn scan() -> windows::core::Result<Vec<Device>> {
        let mut out: Vec<(Device, Option<GUID>)> = Vec::new();
        for proto in [CLASSIC, BLE] {
            let aqs = HSTRING::from(format!(
                "System.Devices.Aep.ProtocolId:=\"{proto}\" AND System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True"));
            let list = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
                &aqs, &props(&[CONNECTED, CONTAINER]), DeviceInformationKind::AssociationEndpoint)?.join()?;
            for di in &list {
                let Ok(id) = di.Id() else { continue };
                let name = di.Name().map(|n| n.to_string_lossy()).unwrap_or_default();
                let (connected, container) = match di.Properties() {
                    Ok(p) => (value(&p, CONNECTED).and_then(|v| v.GetBoolean().ok()).unwrap_or(false),
                              value(&p, CONTAINER).and_then(|v| v.GetGuid().ok())),
                    Err(_) => (false, None),
                };
                if let Some(c) = container
                    && let Some((d, _)) = out.iter_mut().find(|(_, k)| *k == Some(c)) {
                    d.connected |= connected;
                    if d.name.is_empty() { d.name = name; }
                    continue;
                }
                out.push((Device { id: id.to_string_lossy(), name, connected, battery: None }, container));
            }
        }
        for (d, c) in &mut out {
            if d.connected && let Some(c) = c { d.battery = battery(c); }
        }
        Ok(out.into_iter().map(|(d, _)| d).collect())
    }

    /// Batterie (au mieux) : nœuds Device du même conteneur qui exposent la clé batterie.
    fn battery(container: &GUID) -> Option<u8> {
        let aqs = HSTRING::from(format!("System.Devices.ContainerId:=\"{{{container:?}}}\""));
        let list = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &aqs, &props(&[BATTERY]), DeviceInformationKind::Device).ok()?.join().ok()?;
        list.into_iter().find_map(|di| value(&di.Properties().ok()?, BATTERY)?.GetUInt8().ok()).map(|b| b.min(100))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(id: &str, c: bool) -> Device { Device { id: id.into(), name: id.into(), connected: c, battery: None } }
    #[test]
    fn connexions() {
        assert_eq!(diff(&[d("a", false)], &[d("a", true)]), vec![Event::Connected(d("a", true))]);
        assert_eq!(diff(&[d("a", true)], &[d("a", false)]), vec![Event::Disconnected(d("a", false))]);
        assert!(diff(&[d("a", true)], &[d("a", true)]).is_empty());
        assert_eq!(diff(&[], &[d("b", true)]), vec![Event::Connected(d("b", true))]);
    }
}
