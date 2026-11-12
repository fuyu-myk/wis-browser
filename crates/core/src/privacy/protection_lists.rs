//! The host lists each protection tier adds to the built-in lists.

use crate::settings::user_settings::UserSettings;

/// Peter Lowe's ad and tracking servers, in every tier.
pub const PETER_LOWE_LIST: &str =
    "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=1&mimetype=plaintext";
/// HaGeZi's Light list, added by extra protection.
pub const HAGEZI_LIGHT_LIST: &str =
    "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/adblock/light.txt";

impl UserSettings {
    pub fn extra_list(&self) -> Option<&'static str> {
        self.extra_protection.then_some(HAGEZI_LIGHT_LIST)
    }

    /// The tier's lists: Peter Lowe's, then the extra list.
    pub fn protection_lists(&self) -> Vec<&'static str> {
        std::iter::once(PETER_LOWE_LIST)
            .chain(self.extra_list())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::user_settings::UserSettingsPatch;

    fn with_extra(on: bool) -> UserSettings {
        UserSettings::default().with_patch(UserSettingsPatch {
            extra_protection: Some(on),
            ..Default::default()
        })
    }

    #[test]
    fn every_tier_has_peter_lowe_s_list() {
        assert_eq!(with_extra(false).protection_lists(), [PETER_LOWE_LIST]);
        assert_eq!(with_extra(false).extra_list(), None);
    }

    #[test]
    fn extra_protection_adds_hagezi_light() {
        assert_eq!(
            with_extra(true).protection_lists(),
            [PETER_LOWE_LIST, HAGEZI_LIGHT_LIST]
        );
        assert_eq!(with_extra(true).extra_list(), Some(HAGEZI_LIGHT_LIST));
    }

    #[test]
    fn extra_protection_starts_off_for_older_profiles() {
        let mut older = serde_json::to_value(UserSettings::default()).unwrap();
        older.as_object_mut().unwrap().remove("extra_protection");
        let read: UserSettings = serde_json::from_value(older).unwrap();
        assert!(!read.extra_protection);
    }

    #[test]
    fn the_tier_s_lists_are_fetched_with_the_subscriptions_once() {
        let settings = with_extra(true).with_patch(UserSettingsPatch {
            filter_subscriptions: Some(vec![PETER_LOWE_LIST.to_owned()]),
            ..Default::default()
        });
        let lists = settings.subscribed_lists();
        for list in [PETER_LOWE_LIST, HAGEZI_LIGHT_LIST] {
            assert_eq!(lists.iter().filter(|url| *url == list).count(), 1, "{list}");
        }
    }
}
