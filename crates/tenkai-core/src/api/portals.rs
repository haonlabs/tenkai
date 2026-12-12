// Modified for Tenkai (2026).

//! Saved portals: placement, fitting them to the screens, and their overlays.

use crate::{
    event::Event,
    kvm,
    platform::{self, Edge, Portal},
    state::portal_label,
    Core,
};
use std::time::Duration;

impl Core {
    /// Store (or with `None`, remove) the portal to paired device `fingerprint` and put its overlay there.
    /// `sync`: the side changed, so that device puts this one on its opposite edge (or takes it off); resolves
    /// with why it didn't, if it couldn't.
    pub async fn set_portal(
        &self,
        fingerprint: String,
        portal: Option<Portal>,
        sync: bool,
    ) -> Result<Option<String>, String> {
        let (to, alias, phone) = {
            let mut s = self.state.lock().unwrap();
            if !s.settings.is_paired(&fingerprint) {
                return Err("not paired".into());
            }
            match portal {
                Some(p) => s.settings.portals.insert(fingerprint.clone(), p),
                None => s.settings.portals.remove(&fingerprint),
            };
            s.settings.save();
            let alias = s
                .settings
                .paired
                .iter()
                .find(|d| d.fingerprint == fingerprint)
                .map(|d| d.alias.clone())
                .unwrap_or_default();
            let phone = s
                .peers
                .get(&fingerprint)
                .is_some_and(|p| p.info.os == "android");
            (s.addr(&fingerprint, |i| i.kvm_port), alias, phone)
        };
        self.show_portal(&fingerprint, portal)?;
        if !sync {
            return Ok(None);
        }
        let Some(to) = to else {
            return Ok(Some(format!(
                "{alias} is offline: place this computer on its screens there"
            )));
        };
        let edge = portal.map(|p| p.edge);
        let placed = tokio::time::timeout(
            Duration::from_secs(5),
            kvm::place(&self.tls, to, &fingerprint, edge),
        )
        .await;
        Ok(match placed.unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into())) {
            Ok(true) => None,
            // phones before 0.9.3 refused every Place; newer ones always accept
            Ok(false) if phone => Some(format!("{alias} runs an older Tenkai: update it, or set its side on the phone")),
            Ok(false) => Some(format!("{alias} has no free room on that side: place this computer on its screens there")),
            Err(e) => Some(self.explain(&fingerprint, &e)),
        })
    }

    /// Tray, overlay window and its placement for the portal to `fingerprint` (already in settings).
    fn show_portal(&self, fingerprint: &str, portal: Option<Portal>) -> Result<(), String> {
        self.host.refresh_tray();
        let label = portal_label(fingerprint);
        let Some(portal) = portal else {
            self.host.close_window(&label);
            return Ok(());
        };
        self.host
            .open_overlay(&label, Some(fingerprint.to_string()), portal.edge)?;
        self.emit(Event::PortalEdge {
            window: label.clone(),
            edge: portal.edge,
        }); // redraw for a new edge without a restart
        self.host.place_overlay(&label, &portal)
    }

    /// Put paired device `fp` on `edge` here (`None`: off this computer's screens), where that edge still has
    /// room; one already on that edge stays where it is. `false`: not paired, or no room.
    pub fn mirror_portal(&self, fp: &str, edge: Option<Edge>) -> bool {
        let screens = self.host.screens();
        let portal = {
            let mut s = self.state.lock().unwrap();
            if !s.settings.is_paired(fp) {
                return false;
            }
            let portal = match edge {
                Some(e) if s.settings.portals.get(fp).is_some_and(|p| p.edge == e) => return true,
                Some(e) => {
                    let taken: Vec<Portal> = s
                        .settings
                        .portals
                        .iter()
                        .filter(|(f, _)| *f != fp)
                        .map(|(_, p)| *p)
                        .collect();
                    let Some(p) = platform::fit(&screens, e, &taken) else {
                        return false;
                    };
                    s.settings.portals.insert(fp.to_string(), p);
                    Some(p)
                }
                None => {
                    s.settings.portals.remove(fp);
                    None
                }
            };
            s.settings.save();
            portal
        };
        if let Err(e) = self.show_portal(fp, portal) {
            journal!("overlay: {e}");
        }
        self.emit(Event::Device); // the layout map follows
        true
    }

    /// A device paired just now starts on this computer's right edge, full height, unless it already
    /// has a place (a re-pair keeps the user's layout). The other device is told, so it puts this
    /// computer on its opposite edge.
    pub(crate) async fn place_new(&self, fingerprint: &str) {
        let screens = self.host.screens();
        let portal = {
            let s = self.state.lock().unwrap();
            if s.settings.portals.contains_key(fingerprint) {
                return;
            }
            let taken: Vec<Portal> = s.settings.portals.values().copied().collect();
            let Some(portal) = platform::default_portal(&screens, &taken) else {
                return;
            };
            portal
        };
        match self
            .set_portal(fingerprint.to_string(), Some(portal), true)
            .await
        {
            Ok(_) => self.emit(Event::Device),
            Err(e) => journal!("default placement: {e}"),
        }
    }
}
