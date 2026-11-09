//! Writes to the global Git configuration. A test binary of its own, so it is the only test of
//! its process: every test process points GIT_CONFIG_GLOBAL at one file (`common::isolate`), and
//! on Windows rewriting that file while other tests run Git makes their reads fail.

mod common;
use common::{fixture, identity};
use kapygit_core::git::identity::{IdentityKey, IdentityScope, inherit_global_identity, read_identity, write_identity};

#[test]
fn identity_edits_keep_local_overrides_and_can_inherit_again() {
    let f = fixture();
    write_identity(IdentityScope::Global, IdentityKey::Name, "Global Name", Some(&f.local)).unwrap();
    let identity_now = write_identity(IdentityScope::Local, IdentityKey::Email, "local@example.test", Some(&f.local)).unwrap();
    assert_eq!(identity_now.global.name.value, "Global Name");
    assert_eq!(identity_now.local.as_ref().unwrap().email.value, "local@example.test");
    assert!(write_identity(IdentityScope::Local, IdentityKey::Email, "bad", Some(&f.local)).is_err());
    let inherited = inherit_global_identity(&f.local).unwrap();
    assert!(inherited.local.unwrap().email.value.is_empty());
    let missing = read_identity(Some(&f.local.join("nope"))).unwrap();
    assert!(missing.local_error.is_some());
    identity(&f.local);
}
