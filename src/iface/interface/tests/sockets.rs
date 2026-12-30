//! Which sockets are asked, and that none is forgotten that has something to say.

use super::*;
use crate::iface::SocketStorage;
use crate::socket::tcp;
use crate::tests::ASKED;

fn socket() -> tcp::Socket<'static> {
    let buffer = || tcp::SocketBuffer::new(vec![0; 4096]);
    let mut s = tcp::Socket::new(buffer(), buffer());
    s.set_ack_delay(None);
    s
}

fn count<R>(f: impl FnOnce() -> R) -> (usize, R) {
    let before = ASKED.get();
    let r = f();
    (ASKED.get() - before, r)
}

/// To add one does not look for a place among all that are there.
#[test]
fn test_add_does_not_look_at_each_slot() {
    let mut set = SocketSet::new(vec![]);
    let all: Vec<_> = (0..300).map(|_| set.add(socket())).collect();
    assert_eq!(count(|| set.add(socket())).0, 0);
    set.remove(all[299]);
    let (looked, again) = count(|| set.add(socket()));
    assert_eq!((looked, again), (0, all[299]));
}

/// Whoever brings the storage has no more than that, and each place that is empty is found.
#[test]
fn test_storage_that_is_brought() {
    let mut storage = [const { SocketStorage::EMPTY }; 5];
    let mut set = SocketSet::new(&mut storage[..]);
    let all: Vec<_> = (0..5).map(|_| set.add(socket())).collect();
    set.remove(all[3]);
    set.remove(all[1]);
    let mut again = [set.add(socket()), set.add(socket())];
    again.sort();
    assert_eq!(again, [all[1], all[3]]);
    assert_eq!(set.iter().count(), 5);
}
