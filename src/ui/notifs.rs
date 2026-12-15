//! Notifications Windows (Teams, Outlook…) recopiées dans l'encoche. Windows demande l'autorisation une fois.
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub struct Notif { pub id: u32, pub app: String, pub title: String, pub body: String }

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Access { Unknown, Allowed, Denied(String) }

pub struct Notifs { st: Arc<Mutex<(Access, Vec<Notif>)>> }
impl Notifs {
    /// `on` = false : rien n'est démarré. Sinon demande l'accès puis relit les nouvelles notifications (~1 s).
    pub fn start(on: bool, wake: impl Fn() + Send + 'static) -> Notifs {
        let st = Arc::new(Mutex::new((Access::Unknown, Vec::new())));
        #[cfg(windows)] if on { win::spawn(st.clone(), wake); }
        #[cfg(not(windows))] { let _ = (on, wake); }
        Notifs { st }
    }
    pub fn access(&self) -> Access { self.st.lock().unwrap().0.clone() }
    /// Nouvelles notifications depuis le dernier appel.
    pub fn take(&self) -> Vec<Notif> { std::mem::take(&mut self.st.lock().unwrap().1) }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::collections::HashSet;
    use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus as St};
    use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

    pub fn spawn(st: Arc<Mutex<(Access, Vec<Notif>)>>, wake: impl Fn() + Send + 'static) {
        let _ = std::thread::Builder::new().name("perch-notifs".into()).spawn(move || {
            unsafe {
                use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let l = match access() {
                Ok(l) => l,
                Err(why) => { st.lock().unwrap().0 = Access::Denied(why); wake(); return; }
            };
            st.lock().unwrap().0 = Access::Allowed;
            wake();
            let mut seen: Option<HashSet<u32>> = None; // None : premier relevé, on ne rejoue pas l'existant
            loop {
                if let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|op| op.join()) {
                    let now: Vec<UserNotification> = list.into_iter().collect();
                    let ids: HashSet<u32> = now.iter().filter_map(|n| n.Id().ok()).collect();
                    if let Some(old) = &seen {
                        let new: Vec<Notif> = now.iter()
                            .filter(|n| n.Id().is_ok_and(|id| !old.contains(&id)))
                            .filter_map(read).collect();
                        if !new.is_empty() { st.lock().unwrap().1.extend(new); wake(); }
                    }
                    seen = Some(ids); // borné : seulement les ids encore présents
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });
    }

    /// Accès au centre de notifications ; une exe non empaquetée peut être refusée (erreur ou Denied).
    fn access() -> Result<UserNotificationListener, String> {
        let l = UserNotificationListener::Current().map_err(|e| format!("écouteur indisponible : {} ({:#010x})", e.message(), e.code().0))?;
        if l.GetAccessStatus().ok() == Some(St::Allowed) { return Ok(l); }
        let s = l.RequestAccessAsync().and_then(|op| op.join())
            .map_err(|e| format!("demande d'accès refusée : {} ({:#010x})", e.message(), e.code().0))?;
        match s {
            St::Allowed => Ok(l),
            St::Denied => Err("accès aux notifications refusé (Paramètres > Confidentialité > Notifications)".into()),
            St(n) => Err(format!("accès aux notifications non accordé (statut {n})")),
        }
    }

    fn read(n: &UserNotification) -> Option<Notif> {
        let id = n.Id().ok()?;
        let app = n.AppInfo().and_then(|a| a.DisplayInfo()).and_then(|d| d.DisplayName()).map(|s| s.to_string_lossy()).unwrap_or_default();
        let texts: Vec<String> = n.Notification().ok()?.Visual().ok()?
            .GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?).ok()?
            .GetTextElements().ok()?
            .into_iter().filter_map(|t| t.Text().ok().map(|s| s.to_string_lossy())).collect();
        let mut it = texts.into_iter();
        let title = it.next().unwrap_or_default();
        let body = it.filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        Some(Notif { id, app, title, body })
    }
}
