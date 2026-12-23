//! One parallel round of reads over several files.

use crate::{DiskFile, ReadReq};
use base::{Error, Result};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The reads of one file, and the place of each in the order given.
struct Group {
    file: Arc<dyn DiskFile>,
    places: Vec<usize>,
    reads: Vec<ReadReq>,
}

/// Reads from several files with all reads in flight together, and returns the requests in the
/// order given. If one read fails, the others are still waited for and the first error is
/// returned.
pub fn read_across(reads: Vec<(Arc<dyn DiskFile>, ReadReq)>) -> Result<Vec<ReadReq>> {
    let count = reads.len();
    // In the order in which the files first appear, so that a run repeats itself.
    let mut groups: Vec<Group> = Vec::new();
    let mut of_file = BTreeMap::new();
    for (place, (file, read)) in reads.into_iter().enumerate() {
        let at = *of_file
            .entry(Arc::as_ptr(&file).cast::<u8>())
            .or_insert_with(|| {
                groups.push(Group {
                    file: file.clone(),
                    places: Vec::new(),
                    reads: Vec::new(),
                });
                groups.len() - 1
            });
        groups[at].places.push(place);
        groups[at].reads.push(read);
    }

    let mut first_error = None;
    let mut submitted = Vec::with_capacity(groups.len());
    for group in groups {
        match group.file.submit_reads(group.reads) {
            Ok(ticket) => submitted.push((group.file, group.places, ticket)),
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }

    let mut done: Vec<Option<ReadReq>> = (0..count).map(|_| None).collect();
    for (file, places, ticket) in submitted {
        match file.wait(ticket) {
            Ok(reads) => {
                for (place, read) in places.into_iter().zip(reads) {
                    done[place] = Some(read);
                }
            }
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    done.into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| Error::InvalidArgument("a file gave back fewer reads than asked".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AlignedBuf, ReadTicket};
    use std::sync::Mutex;

    type Log = Arc<Mutex<Vec<String>>>;

    /// A file that answers each read with its own number, and notes every call.
    struct Fake {
        number: u8,
        log: Log,
        fail_submit: bool,
        fail_wait: bool,
        lose_a_read: bool,
    }

    impl Fake {
        fn new(number: u8, log: &Log) -> Fake {
            Fake {
                number,
                log: log.clone(),
                fail_submit: false,
                fail_wait: false,
                lose_a_read: false,
            }
        }

        fn note(&self, what: &str) {
            let line = format!("{what} {}", self.number);
            self.log.lock().unwrap().push(line);
        }
    }

    impl DiskFile for Fake {
        fn len(&self) -> Result<u64> {
            Ok(0)
        }

        fn write_at(&self, _: u64, _: &[u8]) -> Result<()> {
            Err(Error::NotSupported("test"))
        }

        fn submit_reads(&self, reads: Vec<ReadReq>) -> Result<ReadTicket> {
            self.note("submit");
            if self.fail_submit {
                return Err(Error::Timeout);
            }
            Ok(ReadTicket::new(Box::new(reads)))
        }

        fn wait(&self, ticket: ReadTicket) -> Result<Vec<ReadReq>> {
            self.note("wait");
            if self.fail_wait {
                return Err(Error::Cancelled);
            }
            let mut reads: Vec<ReadReq> = *ticket.downcast()?;
            for read in &mut reads {
                read.buf.fill(self.number);
            }
            if self.lose_a_read {
                reads.pop();
            }
            Ok(reads)
        }

        fn sync_data(&self) -> Result<()> {
            Err(Error::NotSupported("test"))
        }

        fn truncate(&self, _: u64) -> Result<()> {
            Err(Error::NotSupported("test"))
        }
    }

    fn read_of(file: &Arc<dyn DiskFile>, offset: u64) -> (Arc<dyn DiskFile>, ReadReq) {
        let buf = AlignedBuf::zeroed(1).unwrap();
        (file.clone(), ReadReq { offset, buf })
    }

    fn files(log: &Log, fakes: [fn(&Log) -> Fake; 3]) -> Vec<Arc<dyn DiskFile>> {
        fakes
            .into_iter()
            .map(|fake| Arc::new(fake(log)) as Arc<dyn DiskFile>)
            .collect()
    }

    #[test]
    fn submits_each_file_once_before_waiting_and_keeps_the_order() {
        let log = Log::default();
        let files = files(
            &log,
            [
                |log| Fake::new(1, log),
                |log| Fake::new(2, log),
                |log| Fake::new(3, log),
            ],
        );
        let asked = [2, 0, 1, 2, 0, 2];
        let reads = asked
            .iter()
            .enumerate()
            .map(|(offset, file)| read_of(&files[*file], offset as u64))
            .collect();
        let done = read_across(reads).unwrap();
        let got: Vec<_> = done.iter().map(|r| (r.offset, r.buf[0])).collect();
        assert_eq!(got, [(0, 3), (1, 1), (2, 2), (3, 3), (4, 1), (5, 3)]);
        assert_eq!(
            *log.lock().unwrap(),
            [
                "submit 3", "submit 1", "submit 2", "wait 3", "wait 1", "wait 2"
            ]
        );
    }

    #[test]
    fn waits_for_every_other_file_after_a_failure_and_returns_the_first() {
        let log = Log::default();
        let files = files(
            &log,
            [
                |log| Fake {
                    fail_wait: true,
                    ..Fake::new(1, log)
                },
                |log| Fake {
                    fail_submit: true,
                    ..Fake::new(2, log)
                },
                |log| Fake::new(3, log),
            ],
        );
        let reads = files.iter().map(|file| read_of(file, 0)).collect();
        // The failed submit came first, before any wait.
        assert_eq!(read_across(reads).map(drop), Err(Error::Timeout));
        assert_eq!(
            *log.lock().unwrap(),
            ["submit 1", "submit 2", "submit 3", "wait 1", "wait 3"]
        );
        let reads = vec![read_of(&files[0], 0), read_of(&files[2], 0)];
        assert_eq!(read_across(reads).map(drop), Err(Error::Cancelled));
    }

    #[test]
    fn a_read_that_does_not_come_back_is_an_error() {
        let log = Log::default();
        let file: Arc<dyn DiskFile> = Arc::new(Fake {
            lose_a_read: true,
            ..Fake::new(1, &log)
        });
        let reads = vec![read_of(&file, 0), read_of(&file, 1)];
        assert!(matches!(read_across(reads), Err(Error::InvalidArgument(_))));
        assert!(read_across(Vec::new()).unwrap().is_empty());
    }
}
