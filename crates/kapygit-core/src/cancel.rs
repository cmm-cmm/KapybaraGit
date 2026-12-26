//! Stopping a running operation. A job that can stop carries a [`CancelToken`]; the worker makes
//! it the thread's current token, and the code of the job asks [`check`] at the points where
//! stopping leaves the repository whole: before a repository, before a branch, after a fetch and
//! before the first ref is written. A `git fetch` or `git ls-remote` under way is stopped too
//! (see `git::runner`); every other Git command runs to its end.

use crate::error::{Error, Result};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Shared by everything one operation runs; set once, by the person asking it to stop.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

thread_local! {
    static CURRENT: RefCell<Option<CancelToken>> = const { RefCell::new(None) };
}

/// The token of the job this thread works for.
pub fn current() -> Option<CancelToken> {
    CURRENT.with(|current| current.borrow().clone())
}

/// Runs `work` with `token` as this thread's token, then puts the previous one back.
pub fn with<T>(token: Option<CancelToken>, work: impl FnOnce() -> T) -> T {
    struct Restore(Option<CancelToken>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|current| *current.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(CURRENT.with(|current| current.replace(token)));
    work()
}

/// Whether the current job was asked to stop.
pub fn requested() -> bool {
    CURRENT.with(|current| current.borrow().as_ref().is_some_and(CancelToken::is_cancelled))
}

/// `Err(Error::Cancelled)` once the current job was asked to stop. Call it only where stopping
/// leaves nothing half done.
pub fn check() -> Result<()> {
    if requested() { Err(Error::Cancelled) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_reaches_only_the_work_it_was_given_to() {
        let token = CancelToken::default();
        assert!(check().is_ok());
        with(Some(token.clone()), || {
            assert!(check().is_ok());
            token.cancel();
            assert_eq!(check(), Err(Error::Cancelled));
            with(None, || assert!(check().is_ok()));
            assert!(requested());
        });
        assert!(!requested(), "the token leaves the thread with its work");
    }
}
