//! Where a key lives on macOS: the data-protection keychain, under Wis's own
//! access group, or the login keychain in a build without the entitlement.

use zeroize::Zeroizing;

use crate::VaultError;

pub(crate) type Secret = Zeroizing<Vec<u8>>;

#[derive(Debug)]
pub(crate) enum StoreError {
    Unavailable,
    Failed(VaultError),
}

pub(crate) trait Store {
    fn load(&self) -> Result<Option<Secret>, StoreError>;
    /// Replaces what is there.
    fn store(&self, secret: &[u8]) -> Result<(), StoreError>;
    /// Succeeds when there is nothing to delete.
    fn delete(&self) -> Result<(), StoreError>;
    fn exists(&self) -> Result<bool, StoreError>;
}

/// The key, from the protected store, else from the login store, moving it
/// across.
pub(crate) fn load(
    protected: &impl Store,
    login: &impl Store,
) -> Result<Option<Secret>, VaultError> {
    match protected.load() {
        Ok(Some(secret)) => Ok(Some(secret)),
        Ok(None) => {
            let found = login.load().map_err(failed)?;
            if let Some(secret) = &found {
                move_across(protected, login, secret);
            }
            Ok(found)
        }
        Err(StoreError::Unavailable) => login.load().map_err(failed),
        Err(StoreError::Failed(err)) => Err(err),
    }
}

/// Copies `secret` into the protected store and drops the login copy once
/// the protected one reads back the same. Anything short of that keeps the
/// login copy, and removes a protected copy that reads back wrong.
fn move_across(protected: &impl Store, login: &impl Store, secret: &Secret) {
    if let Err(err) = protected.store(secret) {
        log::warn!("keychain: a key stays in the login keychain: {err:?}");
        return;
    }
    match protected.load() {
        Ok(Some(copy)) if copy == *secret => {
            if let Err(err) = login.delete() {
                log::warn!("keychain: the login copy of a moved key stays: {err:?}");
            }
        }
        read_back => {
            log::warn!("keychain: a moved key read back wrong, so it stays in the login keychain");
            if matches!(read_back, Ok(Some(_))) {
                if let Err(err) = protected.delete() {
                    log::warn!("keychain: a wrong protected copy stays: {err:?}");
                }
            }
        }
    }
}

/// Keeps `secret` in the protected store, or the login store in a build
/// without the protected one.
pub(crate) fn store(
    protected: &impl Store,
    login: &impl Store,
    secret: &[u8],
) -> Result<(), VaultError> {
    match protected.store(secret) {
        Ok(()) => {
            if let Err(err) = login.delete() {
                log::warn!("keychain: the login copy of a replaced key stays: {err:?}");
            }
            Ok(())
        }
        Err(StoreError::Unavailable) => login.store(secret).map_err(failed),
        Err(StoreError::Failed(err)) => Err(err),
    }
}

pub(crate) fn delete(protected: &impl Store, login: &impl Store) -> Result<(), VaultError> {
    match protected.delete() {
        Ok(()) | Err(StoreError::Unavailable) => login.delete().map_err(failed),
        Err(StoreError::Failed(err)) => Err(err),
    }
}

pub(crate) fn exists(protected: &impl Store, login: &impl Store) -> Result<bool, VaultError> {
    match protected.exists() {
        Ok(true) => Ok(true),
        Ok(false) | Err(StoreError::Unavailable) => login.exists().map_err(failed),
        Err(StoreError::Failed(err)) => Err(err),
    }
}

/// A store that, finding no key of its own, takes a copy of the one an
/// earlier build kept elsewhere; that copy stays for the earlier build.
pub(crate) struct Adopting<A, B> {
    pub own: A,
    pub earlier: Option<B>,
}

impl<A: Store, B: Store> Store for Adopting<A, B> {
    fn load(&self) -> Result<Option<Secret>, StoreError> {
        if let Some(secret) = self.own.load()? {
            return Ok(Some(secret));
        }
        let Some(earlier) = &self.earlier else {
            return Ok(None);
        };
        let found = earlier.load()?;
        if let Some(secret) = &found {
            if let Err(err) = self.own.store(secret) {
                log::warn!("keychain: an earlier build's key was not copied: {err:?}");
            }
        }
        Ok(found)
    }

    fn store(&self, secret: &[u8]) -> Result<(), StoreError> {
        self.own.store(secret)
    }

    fn delete(&self) -> Result<(), StoreError> {
        self.own.delete()
    }

    fn exists(&self) -> Result<bool, StoreError> {
        if self.own.exists()? {
            return Ok(true);
        }
        match &self.earlier {
            Some(earlier) => earlier.exists(),
            None => Ok(false),
        }
    }
}

fn failed(err: StoreError) -> VaultError {
    match err {
        StoreError::Unavailable => VaultError::Unsupported,
        StoreError::Failed(err) => err,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    /// A store in memory that can be made unavailable, refuse writes, or keep
    /// something other than what it was given.
    #[derive(Default)]
    struct Fake {
        held: RefCell<Option<Vec<u8>>>,
        unavailable: bool,
        refuses: bool,
        garbles: bool,
        deletes_fail: bool,
        loads: Cell<u32>,
    }

    impl Fake {
        fn holding(secret: &[u8]) -> Self {
            let fake = Self::default();
            *fake.held.borrow_mut() = Some(secret.to_vec());
            fake
        }

        fn unavailable() -> Self {
            Self {
                unavailable: true,
                ..Self::default()
            }
        }

        fn held(&self) -> Option<Vec<u8>> {
            self.held.borrow().clone()
        }
    }

    impl Store for Fake {
        fn load(&self) -> Result<Option<Secret>, StoreError> {
            if self.unavailable {
                return Err(StoreError::Unavailable);
            }
            self.loads.set(self.loads.get() + 1);
            Ok(self.held().map(Zeroizing::new))
        }

        fn store(&self, secret: &[u8]) -> Result<(), StoreError> {
            if self.unavailable {
                return Err(StoreError::Unavailable);
            }
            if self.refuses {
                return Err(StoreError::Failed(VaultError::Keychain("refused".into())));
            }
            let kept = if self.garbles {
                b"garbled".to_vec()
            } else {
                secret.to_vec()
            };
            *self.held.borrow_mut() = Some(kept);
            Ok(())
        }

        fn delete(&self) -> Result<(), StoreError> {
            if self.unavailable {
                return Err(StoreError::Unavailable);
            }
            if self.deletes_fail {
                return Err(StoreError::Failed(VaultError::Keychain("locked".into())));
            }
            *self.held.borrow_mut() = None;
            Ok(())
        }

        fn exists(&self) -> Result<bool, StoreError> {
            if self.unavailable {
                return Err(StoreError::Unavailable);
            }
            Ok(self.held.borrow().is_some())
        }
    }

    fn loaded(protected: &Fake, login: &Fake) -> Option<Vec<u8>> {
        load(protected, login)
            .unwrap()
            .map(|secret| secret.to_vec())
    }

    #[test]
    fn a_protected_key_is_used_as_it_is() {
        let (protected, login) = (Fake::holding(b"new"), Fake::default());
        assert_eq!(loaded(&protected, &login), Some(b"new".to_vec()));
        assert_eq!(protected.held(), Some(b"new".to_vec()));
    }

    #[test]
    fn a_login_key_moves_to_the_protected_store() {
        let (protected, login) = (Fake::default(), Fake::holding(b"old"));
        assert_eq!(loaded(&protected, &login), Some(b"old".to_vec()));
        assert_eq!(protected.held(), Some(b"old".to_vec()));
        assert_eq!(login.held(), None);
    }

    #[test]
    fn a_refused_move_keeps_the_login_key() {
        let protected = Fake {
            refuses: true,
            ..Fake::default()
        };
        let login = Fake::holding(b"old");
        assert_eq!(loaded(&protected, &login), Some(b"old".to_vec()));
        assert_eq!(login.held(), Some(b"old".to_vec()));
    }

    #[test]
    fn a_copy_that_reads_back_wrong_is_removed_and_the_login_key_kept() {
        let protected = Fake {
            garbles: true,
            ..Fake::default()
        };
        let login = Fake::holding(b"old");
        assert_eq!(loaded(&protected, &login), Some(b"old".to_vec()));
        assert_eq!(protected.held(), None);
        assert_eq!(login.held(), Some(b"old".to_vec()));
    }

    #[test]
    fn a_protected_key_never_reads_the_login_store() {
        let (protected, login) = (Fake::holding(b"key"), Fake::holding(b"other"));
        assert_eq!(loaded(&protected, &login), Some(b"key".to_vec()));
        assert_eq!(login.held(), Some(b"other".to_vec()));
        assert_eq!(login.loads.get(), 0);
    }

    #[test]
    fn a_build_adopts_a_copy_of_the_key_an_earlier_build_kept() {
        let adopting = Adopting {
            own: Fake::default(),
            earlier: Some(Fake::holding(b"shared")),
        };
        assert!(adopting.exists().unwrap());
        assert_eq!(
            adopting.load().unwrap().map(|secret| secret.to_vec()),
            Some(b"shared".to_vec())
        );
        assert_eq!(adopting.own.held(), Some(b"shared".to_vec()));
        assert_eq!(
            adopting.earlier.as_ref().unwrap().held(),
            Some(b"shared".to_vec())
        );
        assert!(adopting.exists().unwrap());
    }

    #[test]
    fn a_build_with_its_own_key_ignores_the_earlier_one() {
        let adopting = Adopting {
            own: Fake::holding(b"own"),
            earlier: Some(Fake::holding(b"shared")),
        };
        assert_eq!(
            adopting.load().unwrap().map(|secret| secret.to_vec()),
            Some(b"own".to_vec())
        );
        adopting.store(b"next").unwrap();
        adopting.delete().unwrap();
        assert_eq!(adopting.own.held(), None);
        assert_eq!(
            adopting.earlier.as_ref().unwrap().held(),
            Some(b"shared".to_vec())
        );
        assert_eq!(adopting.earlier.as_ref().unwrap().loads.get(), 0);
    }

    #[test]
    fn without_an_earlier_store_adopting_is_the_own_store() {
        let adopting: Adopting<Fake, Fake> = Adopting {
            own: Fake::default(),
            earlier: None,
        };
        assert_eq!(adopting.load().unwrap().map(|secret| secret.to_vec()), None);
        assert!(!adopting.exists().unwrap());
    }

    #[test]
    fn a_build_without_the_protected_store_keeps_to_the_login_one() {
        let (protected, login) = (Fake::unavailable(), Fake::holding(b"old"));
        assert_eq!(loaded(&protected, &login), Some(b"old".to_vec()));
        store(&protected, &login, b"next").unwrap();
        assert_eq!(login.held(), Some(b"next".to_vec()));
        assert!(exists(&protected, &login).unwrap());
        delete(&protected, &login).unwrap();
        assert_eq!(login.held(), None);
    }

    #[test]
    fn no_key_anywhere_reads_as_none() {
        assert_eq!(loaded(&Fake::default(), &Fake::default()), None);
        assert!(!exists(&Fake::default(), &Fake::default()).unwrap());
    }

    #[test]
    fn a_protected_store_error_is_not_hidden_by_the_login_store() {
        struct Broken;
        impl Store for Broken {
            fn load(&self) -> Result<Option<Secret>, StoreError> {
                Err(StoreError::Failed(VaultError::Keychain("broken".into())))
            }
            fn store(&self, _: &[u8]) -> Result<(), StoreError> {
                Err(StoreError::Failed(VaultError::Keychain("broken".into())))
            }
            fn delete(&self) -> Result<(), StoreError> {
                Err(StoreError::Failed(VaultError::Keychain("broken".into())))
            }
            fn exists(&self) -> Result<bool, StoreError> {
                Err(StoreError::Failed(VaultError::Keychain("broken".into())))
            }
        }
        let login = Fake::holding(b"old");
        assert!(matches!(
            load(&Broken, &login),
            Err(VaultError::Keychain(_))
        ));
        assert!(matches!(
            store(&Broken, &login, b"next"),
            Err(VaultError::Keychain(_))
        ));
        assert_eq!(login.held(), Some(b"old".to_vec()));
        assert_eq!(login.loads.get(), 0);
    }

    #[test]
    fn storing_replaces_the_protected_key_and_drops_the_login_copy() {
        let (protected, login) = (Fake::holding(b"old"), Fake::holding(b"old"));
        store(&protected, &login, b"next").unwrap();
        assert_eq!(protected.held(), Some(b"next".to_vec()));
        assert_eq!(login.held(), None);
    }

    #[test]
    fn deleting_clears_both_stores() {
        let (protected, login) = (Fake::holding(b"new"), Fake::holding(b"old"));
        delete(&protected, &login).unwrap();
        assert_eq!(protected.held(), None);
        assert_eq!(login.held(), None);
    }

    #[test]
    fn a_failed_delete_is_reported() {
        let protected = Fake {
            deletes_fail: true,
            ..Fake::holding(b"new")
        };
        assert!(delete(&protected, &Fake::default()).is_err());
    }

    #[test]
    fn either_store_holding_the_key_counts() {
        assert!(exists(&Fake::holding(b"new"), &Fake::default()).unwrap());
        assert!(exists(&Fake::default(), &Fake::holding(b"old")).unwrap());
    }
}
