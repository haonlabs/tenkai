//! One list of what the OS must allow Tenkai to do, so the app can guide the user before a
//! feature fails. A permission is only `Missing` or `Granted` when the OS gives a reliable query;
//! otherwise it stays `Unknown` ("asks when used") instead of pretending to know.

/// The permissions Tenkai can need. Only the ones for the running OS are listed by [`current`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PermissionId {
    Accessibility,
    LocalNetwork,
    Microphone,
    SystemAudio,
    Firewall,
    Notifications,
}

/// What is known about a permission right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionStatus {
    /// The OS reliably says Tenkai has it.
    Granted,
    /// The OS reliably says Tenkai does not have it (or blocks it).
    Missing,
    /// There is no reliable OS query: the system asks the first time the feature is used.
    Unknown,
}

impl PermissionStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Granted => "Allowed",
            Self::Missing => "Not allowed",
            Self::Unknown => "Asks when used",
        }
    }
}

/// A sharing feature whose permission is optional until the user turns the feature on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feature {
    Sound,
    Microphone,
    Notifications,
}

/// Whether a permission is always required or only for one sharing feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Required,
    Feature(Feature),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    pub id: PermissionId,
    pub title: &'static str,
    /// One line the UI shows: why Tenkai needs it and what breaks without it.
    pub why: &'static str,
    pub scope: Scope,
    pub status: PermissionStatus,
    /// Deep link to the exact system settings pane, when one exists.
    pub settings: Option<&'static str>,
}

impl Permission {
    pub fn is_missing(&self) -> bool {
        self.status == PermissionStatus::Missing
    }

    pub fn is_required(&self) -> bool {
        matches!(self.scope, Scope::Required)
    }
}

/// Permissions that should be shown as needing attention: a missing required one, or an optional
/// one whose feature is turned on and is not granted yet. `Unknown` required permissions stay out
/// of the banner because the OS gives no reliable status for them.
pub fn attention(all: &[Permission], enabled: impl Fn(Feature) -> bool) -> Vec<&Permission> {
    all.iter()
        .filter(|p| match p.scope {
            Scope::Required => p.status == PermissionStatus::Missing,
            Scope::Feature(feature) => enabled(feature) && p.status != PermissionStatus::Granted,
        })
        .collect()
}

/// Every permission that is reliably missing, required or optional.
pub fn missing_count(all: &[Permission]) -> usize {
    all.iter().filter(|p| p.is_missing()).count()
}

/// Missing permissions the app cannot work fully without.
pub fn required_missing_count(all: &[Permission]) -> usize {
    all.iter()
        .filter(|p| p.is_required() && p.is_missing())
        .count()
}

pub fn find(all: &[Permission], id: PermissionId) -> Option<&Permission> {
    all.iter().find(|p| p.id == id)
}

/// The permission a sharing feature needs on this OS, if any.
pub fn feature_permission(feature: Feature) -> Option<PermissionId> {
    #[cfg(target_os = "macos")]
    {
        match feature {
            Feature::Sound => Some(PermissionId::SystemAudio),
            Feature::Microphone => Some(PermissionId::Microphone),
            Feature::Notifications => None,
        }
    }
    #[cfg(target_os = "windows")]
    {
        match feature {
            Feature::Sound => None,
            Feature::Microphone => Some(PermissionId::Microphone),
            Feature::Notifications => Some(PermissionId::Notifications),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = feature;
        None
    }
}

/// The permissions that apply to this OS with the best status each one offers.
pub fn current() -> Vec<Permission> {
    #[cfg(target_os = "macos")]
    {
        use super::macos;
        let accessibility = if macos::input_access_granted() {
            PermissionStatus::Granted
        } else {
            PermissionStatus::Missing
        };
        vec![
            Permission {
                id: PermissionId::Accessibility,
                title: "Accessibility",
                why: "Tenkai can't move the pointer or type on this Mac without it.",
                scope: Scope::Required,
                status: accessibility,
                settings: Some(macos::SETTINGS_ACCESSIBILITY),
            },
            Permission {
                id: PermissionId::LocalNetwork,
                title: "Local Network",
                why: "Tenkai looks for and connects to paired devices over the local network. macOS asks the first time; if you denied it, turn it on here.",
                scope: Scope::Required,
                status: PermissionStatus::Unknown,
                settings: Some(macos::SETTINGS_LOCAL_NETWORK),
            },
            Permission {
                id: PermissionId::Microphone,
                title: "Microphone",
                why: "Sharing this Mac's microphone with a paired device needs it.",
                scope: Scope::Feature(Feature::Microphone),
                status: macos::microphone_status(),
                settings: Some(macos::SETTINGS_MICROPHONE),
            },
            Permission {
                id: PermissionId::SystemAudio,
                title: "System Audio Recording",
                why: "Sharing this Mac's sound needs macOS 14.6 or later and this permission. macOS asks the first time you share sound.",
                scope: Scope::Feature(Feature::Sound),
                status: PermissionStatus::Unknown,
                settings: Some(macos::SETTINGS_SYSTEM_AUDIO),
            },
        ]
    }
    #[cfg(target_os = "windows")]
    {
        use super::windows;
        let firewall = match windows::firewall_status().as_deref() {
            Ok("allowed") => PermissionStatus::Granted,
            Ok("blocked") | Ok("none") => PermissionStatus::Missing,
            _ => PermissionStatus::Unknown,
        };
        vec![
            Permission {
                id: PermissionId::Firewall,
                title: "Windows Firewall",
                why: "Other computers can't find Tenkai or connect to it while Windows Firewall blocks it.",
                scope: Scope::Required,
                status: firewall,
                settings: None,
            },
            Permission {
                id: PermissionId::Microphone,
                title: "Microphone",
                why: "Sharing this computer's microphone with a paired device needs it.",
                scope: Scope::Feature(Feature::Microphone),
                status: windows::microphone_status(),
                settings: Some("ms-settings:privacy-microphone"),
            },
            Permission {
                id: PermissionId::Notifications,
                title: "Notifications",
                why: "Sharing this computer's notifications with a paired device needs Windows' notification access. Windows asks when the feature is first used.",
                scope: Scope::Feature(Feature::Notifications),
                status: PermissionStatus::Unknown,
                settings: Some("ms-settings:privacy-notifications"),
            },
        ]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Vec::new()
    }
}

/// Trigger the OS permission prompt for a permission that asks at use, when the OS gives a way to
/// ask without starting the feature. Currently macOS Microphone (`AVCaptureDevice requestAccess`).
pub fn request(id: PermissionId) {
    #[cfg(target_os = "macos")]
    if id == PermissionId::Microphone {
        super::macos::request_microphone();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = id;
}

/// Open the exact settings pane for `id`. On macOS Accessibility also adds Tenkai to the list and
/// shows the system prompt first, like the old Allow Accessibility button.
pub fn open_settings(id: PermissionId) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if id == PermissionId::Accessibility {
        return super::macos::allow_input();
    }
    let url = settings_url(id)
        .ok_or_else(|| "This permission has no system settings pane".to_string())?;
    super::open_settings_url(url)
}

fn settings_url(id: PermissionId) -> Option<&'static str> {
    #[cfg(target_os = "macos")]
    {
        use super::macos;
        Some(match id {
            PermissionId::Accessibility => macos::SETTINGS_ACCESSIBILITY,
            PermissionId::LocalNetwork => macos::SETTINGS_LOCAL_NETWORK,
            PermissionId::Microphone => macos::SETTINGS_MICROPHONE,
            PermissionId::SystemAudio => macos::SETTINGS_SYSTEM_AUDIO,
            PermissionId::Firewall | PermissionId::Notifications => return None,
        })
    }
    #[cfg(target_os = "windows")]
    {
        match id {
            PermissionId::Microphone => Some("ms-settings:privacy-microphone"),
            PermissionId::Notifications => Some("ms-settings:privacy-notifications"),
            PermissionId::Accessibility
            | PermissionId::LocalNetwork
            | PermissionId::SystemAudio
            | PermissionId::Firewall => None,
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = id;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perm(id: PermissionId, scope: Scope, status: PermissionStatus) -> Permission {
        Permission {
            id,
            title: "test",
            why: "test",
            scope,
            status,
            settings: None,
        }
    }

    fn sample() -> Vec<Permission> {
        vec![
            perm(
                PermissionId::Accessibility,
                Scope::Required,
                PermissionStatus::Missing,
            ),
            perm(
                PermissionId::LocalNetwork,
                Scope::Required,
                PermissionStatus::Unknown,
            ),
            perm(
                PermissionId::Microphone,
                Scope::Feature(Feature::Microphone),
                PermissionStatus::Missing,
            ),
            perm(
                PermissionId::SystemAudio,
                Scope::Feature(Feature::Sound),
                PermissionStatus::Unknown,
            ),
            perm(
                PermissionId::Notifications,
                Scope::Feature(Feature::Notifications),
                PermissionStatus::Granted,
            ),
        ]
    }

    #[test]
    fn counts_only_reliably_missing_permissions() {
        let all = sample();
        // Accessibility and Microphone are missing; Unknown ones are not reported as missing.
        assert_eq!(missing_count(&all), 2);
        assert_eq!(required_missing_count(&all), 1);
    }

    #[test]
    fn attention_always_shows_missing_required_and_respects_feature_switches() {
        let all = sample();
        let none_enabled = attention(&all, |_| false);
        assert_eq!(
            none_enabled.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![PermissionId::Accessibility],
            "only the missing required permission is shown while every feature is off"
        );

        let mic_only = attention(&all, |f| f == Feature::Microphone);
        assert_eq!(
            mic_only.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![PermissionId::Accessibility, PermissionId::Microphone],
            "an enabled feature whose permission is missing is listed"
        );

        let sound_only = attention(&all, |f| f == Feature::Sound);
        assert_eq!(
            sound_only.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![PermissionId::Accessibility, PermissionId::SystemAudio],
            "an enabled feature with an unknown status gets check-at-use guidance"
        );

        let all_on = attention(&all, |_| true);
        assert!(
            !all_on.iter().any(|p| p.id == PermissionId::Notifications),
            "a granted feature permission needs no attention"
        );
        assert!(
            !all_on.iter().any(|p| p.id == PermissionId::LocalNetwork),
            "an unknown required permission stays out of the attention list"
        );
    }

    #[test]
    fn unknown_and_granted_required_permissions_do_not_demand_attention() {
        let all = vec![
            perm(
                PermissionId::LocalNetwork,
                Scope::Required,
                PermissionStatus::Unknown,
            ),
            perm(
                PermissionId::Firewall,
                Scope::Required,
                PermissionStatus::Granted,
            ),
        ];
        assert!(attention(&all, |_| true).is_empty());
        assert_eq!(missing_count(&all), 0);
        assert_eq!(required_missing_count(&all), 0);
    }

    #[test]
    fn find_locates_a_permission_by_id() {
        let all = sample();
        assert_eq!(
            find(&all, PermissionId::SystemAudio).map(|p| p.status),
            Some(PermissionStatus::Unknown)
        );
        assert!(find(&all, PermissionId::Firewall).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_lists_every_permission_with_a_fix() {
        let all = current();
        assert_eq!(
            all.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![
                PermissionId::Accessibility,
                PermissionId::LocalNetwork,
                PermissionId::Microphone,
                PermissionId::SystemAudio,
            ]
        );
        assert!(all.iter().all(|p| !p.title.is_empty() && !p.why.is_empty()));
        assert!(
            all.iter().all(|p| p.settings.is_some()),
            "every macOS permission has a settings pane deep link"
        );
        assert_eq!(
            feature_permission(Feature::Microphone),
            Some(PermissionId::Microphone)
        );
        assert_eq!(
            feature_permission(Feature::Sound),
            Some(PermissionId::SystemAudio)
        );
        assert_eq!(feature_permission(Feature::Notifications), None);
    }
}
