//! The macOS keychain items behind [`key_store`](crate::key_store): the login
//! keychain, and the data-protection keychain under Wis's access group, which
//! only a build signed with the matching provisioning profile can reach.
//!
//! A query that does not say which keychain it means reaches both, so every
//! query here says.

use std::ffi::c_void;

use core_foundation::base::{CFOptionFlags, CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::{CFString, CFStringRef};
use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::base::Error;
use security_framework::passwords::{
    delete_generic_password_options, generic_password, set_generic_password_options,
    AccessControlOptions, PasswordOptions,
};
use security_framework_sys::item::{
    kSecReturnAttributes, kSecUseAuthenticationContext, kSecUseAuthenticationUI,
    kSecUseDataProtectionKeychain,
};
use security_framework_sys::keychain_item::SecItemCopyMatching;
use zeroize::Zeroizing;

use crate::key_store::{Secret, Store, StoreError};
use crate::VaultError;

/// errSecItemNotFound.
const ITEM_NOT_FOUND: i32 = -25300;
/// errSecMissingEntitlement.
const MISSING_ENTITLEMENT: i32 = -34018;
/// errSecInteractionNotAllowed.
const INTERACTION_NOT_ALLOWED: i32 = -25308;

#[link(name = "Security", kind = "framework")]
extern "C" {
    /// Deprecated for a non-interactive `LAContext`, but still honoured.
    static kSecUseAuthenticationUIFail: CFStringRef;
}

/// A local-authentication context the user has just passed.
pub struct AuthContext(CFType);

// SAFETY: an LAContext may be used from any thread; Wis passes it from the
// prompt's thread to the keychain read's and never shares it.
unsafe impl Send for AuthContext {}

impl AuthContext {
    /// # Safety
    /// `context` is an `LAContext` the caller owns (+1), whose policy the user
    /// has just passed. Ownership moves here.
    pub unsafe fn from_owned(context: *mut c_void) -> Self {
        Self(unsafe { CFType::wrap_under_create_rule(context as CFTypeRef) })
    }
}

/// Who may read a protected item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    /// Touch ID, Apple Watch or the login password, each time, while the Mac
    /// is unlocked.
    UserPresence,
    /// Wis, without asking, once the Mac has been unlocked since it started.
    AfterFirstUnlock,
}

impl Access {
    fn rule(self) -> (ProtectionMode, CFOptionFlags) {
        match self {
            Self::UserPresence => (
                ProtectionMode::AccessibleWhenUnlockedThisDeviceOnly,
                AccessControlOptions::USER_PRESENCE.bits(),
            ),
            Self::AfterFirstUnlock => (ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly, 0),
        }
    }
}

pub(crate) struct LoginItem {
    pub service: &'static str,
    pub account: &'static str,
}

impl LoginItem {
    fn options(&self) -> PasswordOptions {
        let mut options = PasswordOptions::new_generic_password(self.service, self.account);
        in_keychain(&mut options, false);
        options
    }
}

impl Store for LoginItem {
    fn load(&self) -> Result<Option<Secret>, StoreError> {
        read(self.options())
    }

    fn store(&self, secret: &[u8]) -> Result<(), StoreError> {
        self.delete()?;
        set_generic_password_options(secret, self.options()).map_err(failed)
    }

    fn delete(&self) -> Result<(), StoreError> {
        remove(self.options())
    }

    fn exists(&self) -> Result<bool, StoreError> {
        presence(lookup(self.options()))
    }

    fn name(&self) -> &'static str {
        self.account
    }
}

pub(crate) struct ProtectedItem<'a> {
    pub service: &'static str,
    pub account: &'static str,
    pub access: Access,
    /// Spares a second prompt when reading a [`Access::UserPresence`] item.
    pub auth: Option<&'a AuthContext>,
}

impl ProtectedItem<'_> {
    fn options(&self) -> PasswordOptions {
        let mut options = PasswordOptions::new_generic_password(self.service, self.account);
        in_keychain(&mut options, true);
        options
    }

    fn access_control(&self) -> Result<SecAccessControl, StoreError> {
        let (mode, flags) = self.access.rule();
        SecAccessControl::create_with_protection(Some(mode), flags).map_err(failed)
    }

    fn add_options(&self) -> Result<PasswordOptions, StoreError> {
        let control = self.access_control()?;
        let mut options = self.options();
        options.set_access_control(control);
        Ok(options)
    }

    /// Fails instead of asking: even an attributes query on a
    /// [`Access::UserPresence`] item asks.
    fn lookup_options(&self) -> PasswordOptions {
        let mut options = self.options();
        // SAFETY: Security framework constants.
        let (key, fail) = unsafe { (kSecUseAuthenticationUI, kSecUseAuthenticationUIFail) };
        // SAFETY: `fail` is a static Security framework constant.
        let fail = unsafe { CFString::wrap_under_get_rule(fail) };
        push(&mut options, key, fail.into_CFType());
        options
    }
}

impl Store for ProtectedItem<'_> {
    fn load(&self) -> Result<Option<Secret>, StoreError> {
        let mut options = self.options();
        if let Some(auth) = self.auth {
            // SAFETY: a Security framework constant.
            push(
                &mut options,
                unsafe { kSecUseAuthenticationContext },
                auth.0.clone(),
            );
        }
        read(options)
    }

    fn store(&self, secret: &[u8]) -> Result<(), StoreError> {
        let options = self.add_options()?;
        self.delete()?;
        set_generic_password_options(secret, options).map_err(failed)
    }

    fn delete(&self) -> Result<(), StoreError> {
        remove(self.options())
    }

    fn exists(&self) -> Result<bool, StoreError> {
        protected_presence(lookup(self.lookup_options()))
    }

    fn name(&self) -> &'static str {
        self.account
    }
}

/// Points `options` at the protected keychain alone, or the login one alone.
fn in_keychain(options: &mut PasswordOptions, protected: bool) {
    let flag = CFBoolean::from(protected).into_CFType();
    // SAFETY: a Security framework constant.
    push(options, unsafe { kSecUseDataProtectionKeychain }, flag);
}

fn push(options: &mut PasswordOptions, key: CFStringRef, value: CFType) {
    // SAFETY: `key` is one of the Security framework's static `kSec*` constants.
    let key = unsafe { CFString::wrap_under_get_rule(key) };
    #[allow(deprecated)]
    options.query.push((key, value));
}

fn read(options: PasswordOptions) -> Result<Option<Secret>, StoreError> {
    match generic_password(options) {
        Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
        Err(err) if err.code() == ITEM_NOT_FOUND => Ok(None),
        Err(err) => Err(failed(err)),
    }
}

fn remove(options: PasswordOptions) -> Result<(), StoreError> {
    match delete_generic_password_options(options) {
        Ok(()) => Ok(()),
        Err(err) if err.code() == ITEM_NOT_FOUND => Ok(()),
        Err(err) => Err(failed(err)),
    }
}

/// Looks for the item, asking for its attributes only.
fn lookup(mut options: PasswordOptions) -> i32 {
    // SAFETY: a Security framework constant.
    let attributes = unsafe { kSecReturnAttributes };
    push(
        &mut options,
        attributes,
        CFBoolean::true_value().into_CFType(),
    );
    #[allow(deprecated)]
    let query = CFDictionary::from_CFType_pairs(&options.query);
    let mut result: CFTypeRef = std::ptr::null();
    // SAFETY: a well-formed query dictionary; `result` is +1 when set.
    let status = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef(), &mut result) };
    if !result.is_null() {
        // SAFETY: returned under the create rule; released here.
        drop(unsafe { CFType::wrap_under_create_rule(result) });
    }
    status
}

fn presence(status: i32) -> Result<bool, StoreError> {
    match status {
        0 => Ok(true),
        ITEM_NOT_FOUND => Ok(false),
        code => Err(failed(Error::from_code(code))),
    }
}

/// A protected item that would ask before it is read is there.
fn protected_presence(status: i32) -> Result<bool, StoreError> {
    match status {
        INTERACTION_NOT_ALLOWED => Ok(true),
        status => presence(status),
    }
}

fn failed(err: Error) -> StoreError {
    if err.code() == MISSING_ENTITLEMENT {
        StoreError::Unavailable
    } else {
        StoreError::Failed(VaultError::Keychain(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use security_framework_sys::item::kSecAttrAccessControl;

    use super::*;

    fn value(options: &PasswordOptions, key: CFStringRef) -> Option<CFType> {
        // SAFETY: `key` is a Security framework constant.
        let key = unsafe { CFString::wrap_under_get_rule(key) };
        #[allow(deprecated)]
        options
            .query
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.clone())
    }

    /// The value `options` gives `kSecUseDataProtectionKeychain`, if any.
    fn keychain_flag(options: &PasswordOptions) -> Option<bool> {
        // SAFETY: a Security framework constant.
        value(options, unsafe { kSecUseDataProtectionKeychain })
            .and_then(|value| value.downcast::<CFBoolean>())
            .map(bool::from)
    }

    #[test]
    fn a_protected_item_is_added_with_its_access_control() {
        for access in [Access::AfterFirstUnlock, Access::UserPresence] {
            let item = ProtectedItem {
                service: "wis-test",
                account: "key",
                access,
                auth: None,
            };
            let options = item.add_options().unwrap();
            assert_eq!(keychain_flag(&options), Some(true));
            // SAFETY: a Security framework constant.
            let control = value(&options, unsafe { kSecAttrAccessControl });
            assert!(control.is_some_and(|control| control.instance_of::<SecAccessControl>()));
        }
    }

    #[test]
    fn a_login_query_keeps_to_the_login_keychain() {
        let item = LoginItem {
            service: "wis-test",
            account: "key",
        };
        assert_eq!(keychain_flag(&item.options()), Some(false));
    }

    #[test]
    fn only_a_user_presence_item_asks_before_it_is_read() {
        assert!(matches!(
            Access::AfterFirstUnlock.rule(),
            (ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly, 0)
        ));
        assert!(matches!(
            Access::UserPresence.rule(),
            (ProtectionMode::AccessibleWhenUnlockedThisDeviceOnly, flags)
                if flags == AccessControlOptions::USER_PRESENCE.bits()
        ));
        for access in [Access::AfterFirstUnlock, Access::UserPresence] {
            let item = ProtectedItem {
                service: "wis-test",
                account: "key",
                access,
                auth: None,
            };
            assert!(item.access_control().is_ok());
        }
    }

    #[test]
    fn a_protected_lookup_fails_instead_of_asking() {
        let item = ProtectedItem {
            service: "wis-test",
            account: "key",
            access: Access::UserPresence,
            auth: None,
        };
        let options = item.lookup_options();
        assert_eq!(keychain_flag(&options), Some(true));
        // SAFETY: Security framework constants.
        let (key, fail) = unsafe { (kSecUseAuthenticationUI, kSecUseAuthenticationUIFail) };
        // SAFETY: `fail` is a static Security framework constant.
        let fail = unsafe { CFString::wrap_under_get_rule(fail) };
        assert!(value(&options, key)
            .and_then(|value| value.downcast::<CFString>())
            .is_some_and(|value| value == fail));
    }

    #[test]
    fn a_protected_item_that_would_ask_is_there() {
        assert!(matches!(protected_presence(0), Ok(true)));
        assert!(matches!(
            protected_presence(INTERACTION_NOT_ALLOWED),
            Ok(true)
        ));
        assert!(matches!(protected_presence(ITEM_NOT_FOUND), Ok(false)));
        assert!(matches!(
            protected_presence(MISSING_ENTITLEMENT),
            Err(StoreError::Unavailable)
        ));
    }

    #[test]
    fn a_login_lookup_that_cannot_answer_is_an_error() {
        assert!(matches!(presence(0), Ok(true)));
        assert!(matches!(presence(ITEM_NOT_FOUND), Ok(false)));
        assert!(matches!(
            presence(INTERACTION_NOT_ALLOWED),
            Err(StoreError::Failed(_))
        ));
        assert!(matches!(
            presence(MISSING_ENTITLEMENT),
            Err(StoreError::Unavailable)
        ));
    }

    #[test]
    fn a_protected_query_keeps_to_the_protected_keychain() {
        let item = ProtectedItem {
            service: "wis-test",
            account: "key",
            access: Access::UserPresence,
            auth: None,
        };
        assert_eq!(keychain_flag(&item.options()), Some(true));
    }
}
