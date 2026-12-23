//! Randomness from the operating system: `getrandom` on Linux, `/dev/urandom` on macOS.
//!
//! A source that fails stops the program. There is no safe weaker source for keys.

use crate::Rng;
use std::io::ErrorKind;

pub(super) struct OsRng;

impl Rng for OsRng {
    fn fill(&self, out: &mut [u8]) {
        fill_from(out, read_some);
    }
}

#[cfg(target_os = "linux")]
fn read_some(out: &mut [u8]) -> std::io::Result<usize> {
    Ok(rustix::rand::getrandom(
        out,
        rustix::rand::GetRandomFlags::empty(),
    )?)
}

#[cfg(target_vendor = "apple")]
fn read_some(out: &mut [u8]) -> std::io::Result<usize> {
    use std::fs::File;
    use std::io::Read;
    use std::sync::OnceLock;

    static SOURCE: OnceLock<File> = OnceLock::new();
    let mut source = SOURCE.get_or_init(|| {
        File::open("/dev/urandom")
            .unwrap_or_else(|error| panic!("cannot open the source of randomness: {error}"))
    });
    source.read(out)
}

/// Calls `source` until `out` is full.
fn fill_from(out: &mut [u8], mut source: impl FnMut(&mut [u8]) -> std::io::Result<usize>) {
    let mut done = 0;
    while done < out.len() {
        match source(&mut out[done..]) {
            Ok(0) => panic!("the source of randomness gave no bytes"),
            Ok(got) => done += got,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => panic!("the source of randomness failed: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_whole_buffer_with_fresh_bytes() {
        let mut first = vec![0; 1 << 16];
        let mut second = first.clone();
        OsRng.fill(&mut first);
        OsRng.fill(&mut second);
        assert_ne!(first, second);
        // 64 zero bytes in a row are one chance in 2^512: a part that was left out.
        for buf in [&first, &second] {
            assert!(buf.chunks(64).all(|part| part.iter().any(|b| *b != 0)));
        }
        OsRng.fill(&mut []);
    }

    #[test]
    fn goes_on_after_part_of_the_bytes_and_after_an_interruption() {
        let mut calls = 0;
        let mut out = [0; 10];
        fill_from(&mut out, |rest| {
            calls += 1;
            if calls == 2 {
                return Err(ErrorKind::Interrupted.into());
            }
            let got = rest.len().min(4);
            rest[..got].fill(calls);
            Ok(got)
        });
        assert_eq!(out, [1, 1, 1, 1, 3, 3, 3, 3, 4, 4]);
    }

    #[test]
    #[should_panic(expected = "the source of randomness failed")]
    fn a_failing_source_stops_the_program() {
        fill_from(&mut [0; 4], |_| Err(ErrorKind::PermissionDenied.into()));
    }

    #[test]
    #[should_panic(expected = "gave no bytes")]
    fn an_empty_source_stops_the_program() {
        fill_from(&mut [0; 4], |_| Ok(0));
    }
}
