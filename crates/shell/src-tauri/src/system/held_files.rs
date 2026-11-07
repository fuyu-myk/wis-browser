//! Windows virus scanners briefly hold a new file open, refusing its rename
//! or removal; these wait for them, and do nothing more elsewhere.

use std::path::Path;
use std::time::Duration;

const WAITS: &[Duration] = if cfg!(windows) {
    &[
        Duration::from_millis(10),
        Duration::from_millis(50),
        Duration::from_millis(100),
        Duration::from_millis(250),
        Duration::from_millis(500),
    ]
} else {
    &[]
};

/// Access denied, sharing violation or lock violation.
pub(crate) fn held(err: &std::io::Error) -> bool {
    cfg!(windows) && matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

pub(crate) fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    patiently(WAITS, held, std::thread::sleep, || {
        std::fs::rename(from, to)
    })
}

pub(crate) fn hard_link(from: &Path, to: &Path) -> std::io::Result<()> {
    patiently(WAITS, held, std::thread::sleep, || {
        std::fs::hard_link(from, to)
    })
}

pub(crate) fn remove(path: &Path) -> std::io::Result<()> {
    patiently(WAITS, held, std::thread::sleep, || {
        std::fs::remove_file(path)
    })
}

/// Tries again after each wait while `transient` says the error will pass.
fn patiently<T>(
    waits: &[Duration],
    transient: impl Fn(&std::io::Error) -> bool,
    mut sleep: impl FnMut(Duration),
    mut attempt: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let mut waits = waits.iter();
    loop {
        match attempt() {
            Err(err) if transient(&err) => match waits.next() {
                Some(&wait) => sleep(wait),
                None => return Err(err),
            },
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;

    #[test]
    fn a_held_rename_is_tried_again_after_each_wait_then_given_up() {
        let busy = || std::io::Error::from(ErrorKind::ResourceBusy);
        let transient = |err: &std::io::Error| err.kind() == ErrorKind::ResourceBusy;
        let waits = [Duration::from_millis(1), Duration::from_millis(2)];

        let mut slept = Vec::new();
        let mut held = 2;
        let done = patiently(
            &waits,
            transient,
            |wait| slept.push(wait),
            || {
                if held == 0 {
                    return Ok(7);
                }
                held -= 1;
                Err(busy())
            },
        );
        assert_eq!(done.unwrap(), 7);
        assert_eq!(slept, waits);

        let mut tries = 0;
        let given_up = patiently(
            &waits,
            transient,
            |_| {},
            || {
                tries += 1;
                Err::<(), _>(busy())
            },
        );
        assert_eq!(given_up.unwrap_err().kind(), ErrorKind::ResourceBusy);
        assert_eq!(tries, 3);

        let mut tries = 0;
        let other = patiently(
            &waits,
            transient,
            |_| {},
            || {
                tries += 1;
                Err::<(), _>(ErrorKind::NotFound.into())
            },
        );
        assert_eq!(other.unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(tries, 1, "only a held file is waited for");
    }

    #[cfg(windows)]
    #[test]
    fn a_file_another_program_holds_counts_as_held() {
        for code in [5, 32, 33] {
            assert!(held(&std::io::Error::from_raw_os_error(code)), "{code}");
        }
        assert!(!held(&std::io::Error::from_raw_os_error(2)));
    }
}
