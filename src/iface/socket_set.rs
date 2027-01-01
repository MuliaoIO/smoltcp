use core::fmt;
use managed::ManagedSlice;

use super::socket_meta::Meta;
#[cfg(feature = "socket-tcp")]
use crate::socket::tcp;
use crate::socket::{AnySocket, Socket};
use crate::time::Instant;
#[cfg(feature = "socket-tcp")]
use crate::wire::IpEndpoint;

/// Opaque struct with space for storing one socket.
///
/// This is public so you can use it to allocate space for storing
/// sockets when creating an Interface.
#[derive(Debug, Default)]
pub struct SocketStorage<'a> {
    inner: Option<Item<'a>>,
    links: Links,
}

impl<'a> SocketStorage<'a> {
    pub const EMPTY: Self = Self {
        inner: None,
        links: Links::NONE,
    };
}

/// No slot.
const NO: usize = usize::MAX;

/// What a slot has of the lists of its set. They live in the slots, so that they need no memory of their own, with or
/// without a heap, and can neither overflow nor grow with what has come and gone.
#[derive(Debug, Clone, Copy)]
struct Links {
    /// Is it in the queue of those that are to be asked, and who is behind it there.
    queued: bool,
    behind: usize,
    /// The timers are a binary heap. This is the part of it that lives in this slot, and has nothing to do with the
    /// socket here: whose timer is at this place.
    timer_here: usize,
    /// Where the timer of this socket is in the heap, and when it runs out.
    timer: usize,
    runs_out: Instant,
    /// The table of TCP sockets, by their ends. This is the part of it that lives in this slot: the first of those
    /// that belong to this bucket.
    #[cfg(feature = "socket-tcp")]
    first: usize,
    /// In which bucket this socket is, and who is next there.
    #[cfg(feature = "socket-tcp")]
    bucket: usize,
    #[cfg(feature = "socket-tcp")]
    next: usize,
    /// Its ends may be others than when it was put into the table, and who else's.
    #[cfg(feature = "socket-tcp")]
    moved: bool,
    #[cfg(feature = "socket-tcp")]
    next_moved: usize,
    /// While the slot is empty: the next empty one.
    next_empty: usize,
}

impl Links {
    const NONE: Self = Self {
        queued: false,
        behind: NO,
        timer_here: NO,
        timer: NO,
        runs_out: Instant::ZERO,
        #[cfg(feature = "socket-tcp")]
        first: NO,
        #[cfg(feature = "socket-tcp")]
        bucket: NO,
        #[cfg(feature = "socket-tcp")]
        next: NO,
        #[cfg(feature = "socket-tcp")]
        moved: false,
        #[cfg(feature = "socket-tcp")]
        next_moved: NO,
        next_empty: NO,
    };
}

impl Default for Links {
    fn default() -> Self {
        Self::NONE
    }
}

/// An item of a socket set.
#[derive(Debug)]
pub(crate) struct Item<'a> {
    pub(crate) meta: Meta,
    pub(crate) socket: Socket<'a>,
}

/// A handle, identifying a socket in an Interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct SocketHandle(usize);

impl fmt::Display for SocketHandle {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// An extensible set of sockets.
///
/// The lifetime `'a` is used when storing a `Socket<'a>`.  If you're using
/// owned buffers for your sockets (passed in as `Vec`s) you can use
/// `SocketSet<'static>`.
///
/// Not every socket is asked for every packet. A socket is in one of three states:
///
/// - In the queue: something has happened to it, or it had more to send. It is asked when it can send, and what it wants
///   next.
/// - It has a timer. It is asked when that runs out.
/// - Neither. It waits for something to happen: a packet for it, or somebody who takes it as mutable.
#[derive(Debug)]
pub struct SocketSet<'a> {
    sockets: ManagedSlice<'a, SocketStorage<'a>>,
    /// The queue. A slot in it may have become empty.
    head: usize,
    tail: usize,
    queued: usize,
    /// How many timers run.
    timers: usize,
    /// Those that may not be where they belong in the table.
    #[cfg(feature = "socket-tcp")]
    moved: usize,
    /// The empty slots.
    empty: usize,
    /// With which addresses of the interface it was asked last.
    addresses: u64,
}

impl<'a> SocketSet<'a> {
    /// Create a socket set using the provided storage.
    pub fn new<SocketsT>(sockets: SocketsT) -> SocketSet<'a>
    where
        SocketsT: Into<ManagedSlice<'a, SocketStorage<'a>>>,
    {
        let mut set = SocketSet {
            sockets: sockets.into(),
            head: NO,
            tail: NO,
            queued: 0,
            timers: 0,
            #[cfg(feature = "socket-tcp")]
            moved: NO,
            empty: NO,
            addresses: 0,
        };
        // All of it is empty: nobody can take back the storage of a set, with what is in it.
        for i in (0..set.sockets.len()).rev() {
            set.sockets[i].links.next_empty = set.empty;
            set.empty = i;
        }
        set
    }

    /// Add a socket to the set, and return its handle.
    ///
    /// # Panics
    /// This function panics if the storage is fixed-size (not a `Vec`) and is full.
    pub fn add<T: AnySocket<'a>>(&mut self, socket: T) -> SocketHandle {
        let index = match self.empty {
            NO => match &mut self.sockets {
                ManagedSlice::Borrowed(_) => panic!("adding a socket to a full SocketSet"),
                #[cfg(feature = "alloc")]
                ManagedSlice::Owned(sockets) => {
                    sockets.push(SocketStorage::EMPTY);
                    #[cfg(feature = "socket-tcp")]
                    self.table_has_grown();
                    self.sockets.len() - 1
                }
            },
            index => {
                self.empty = self.sockets[index].links.next_empty;
                index
            }
        };

        net_trace!("[{}]: adding", index);
        let handle = SocketHandle(index);
        let mut meta = Meta::default();
        meta.handle = handle;
        self.sockets[index].inner = Some(Item {
            meta,
            socket: socket.upcast(),
        });
        self.touch(index);
        handle
    }

    /// Get a socket from the set by its handle, as mutable.
    ///
    /// # Panics
    /// This function may panic if the handle does not belong to this socket set
    /// or the socket has the wrong type.
    pub fn get<T: AnySocket<'a>>(&self, handle: SocketHandle) -> &T {
        match self.sockets[handle.0].inner.as_ref() {
            Some(item) => {
                T::downcast(&item.socket).expect("handle refers to a socket of a wrong type")
            }
            None => panic!("handle does not refer to a valid socket"),
        }
    }

    /// Get a mutable socket from the set by its handle, as mutable.
    ///
    /// Something may have been done to it then, so it is asked at the next poll whether it has anything to send. To only
    /// look at it, use [`get`](Self::get).
    ///
    /// # Panics
    /// This function may panic if the handle does not belong to this socket set
    /// or the socket has the wrong type.
    pub fn get_mut<T: AnySocket<'a>>(&mut self, handle: SocketHandle) -> &mut T {
        self.touch(handle.0);
        match self.sockets[handle.0].inner.as_mut() {
            Some(item) => T::downcast_mut(&mut item.socket)
                .expect("handle refers to a socket of a wrong type"),
            None => panic!("handle does not refer to a valid socket"),
        }
    }

    /// Remove a socket from the set, without changing its state.
    ///
    /// # Panics
    /// This function may panic if the handle does not belong to this socket set.
    pub fn remove(&mut self, handle: SocketHandle) -> Socket<'a> {
        net_trace!("[{}]: removing", handle.0);
        match self.sockets[handle.0].inner.take() {
            Some(item) => {
                // It may stay in the queue: whoever comes there sees that the slot is empty, or asks who is in it then.
                self.stop_timer(handle.0);
                #[cfg(feature = "socket-tcp")]
                self.leave_table(handle.0);
                self.sockets[handle.0].links.next_empty = self.empty;
                self.empty = handle.0;
                item.socket
            }
            None => panic!("handle does not refer to a valid socket"),
        }
    }

    /// Get an iterator to the inner sockets.
    pub fn iter(&self) -> impl Iterator<Item = (SocketHandle, &Socket<'a>)> {
        self.items().map(|i| (i.meta.handle, &i.socket))
    }

    /// Get a mutable iterator to the inner sockets.
    ///
    /// All of them are asked at the next poll whether they have anything to send, as after [`get_mut`](Self::get_mut).
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (SocketHandle, &mut Socket<'a>)> {
        self.touch_all();
        self.sockets
            .iter_mut()
            .filter_map(|x| x.inner.as_mut())
            .map(|i| (i.meta.handle, &mut i.socket))
    }

    /// Iterate every socket in this set.
    pub(crate) fn items(&self) -> impl Iterator<Item = &Item<'a>> + '_ {
        self.sockets.iter().filter_map(|x| x.inner.as_ref())
    }

    /// How many slots there are, empty ones too.
    pub(crate) fn slots(&self) -> usize {
        self.sockets.len()
    }

    /// What is in a slot. **Whoever changes the socket has to say so with [`touch`](Self::touch)**, or it is not asked
    /// what it wants to send.
    pub(crate) fn item_mut(&mut self, i: usize) -> Option<&mut Item<'a>> {
        self.sockets[i].inner.as_mut()
    }

    /// The socket in a slot, if there is one and it is of that kind. See [`item_mut`](Self::item_mut).
    pub(crate) fn socket_mut<T: AnySocket<'a>>(&mut self, i: usize) -> Option<&mut T> {
        T::downcast_mut(&mut self.item_mut(i)?.socket)
    }

    /// Something has happened to it, or may have.
    pub(crate) fn touch(&mut self, i: usize) {
        self.stop_timer(i);
        self.queue(i);
        #[cfg(feature = "socket-tcp")]
        self.may_have_moved(i);
    }

    fn touch_all(&mut self) {
        for i in 0..self.sockets.len() {
            if self.sockets[i].inner.is_some() {
                self.touch(i);
            }
        }
    }

    /// The interface has other addresses than the last time: a connection may have lost its own.
    pub(crate) fn asked_with(&mut self, addresses: u64) {
        if self.addresses != addresses {
            self.addresses = addresses;
            self.touch_all();
        }
    }

    /// Puts it behind all that are in the queue.
    pub(crate) fn queue(&mut self, i: usize) {
        let links = &mut self.sockets[i].links;
        if links.queued {
            return;
        }
        links.queued = true;
        links.behind = NO;
        match self.tail {
            NO => self.head = i,
            last => self.sockets[last].links.behind = i,
        }
        self.tail = i;
        self.queued += 1;
    }

    /// It was its turn, and it could not go: it is the first of the queue again.
    pub(crate) fn queue_first(&mut self, i: usize) {
        let links = &mut self.sockets[i].links;
        debug_assert!(!links.queued);
        links.queued = true;
        links.behind = self.head;
        if self.head == NO {
            self.tail = i;
        }
        self.head = i;
        self.queued += 1;
    }

    /// How many are in the queue, with those whose timer has run out.
    pub(crate) fn due(&mut self, now: Instant) -> usize {
        while self.timers > 0 && self.time_at(0) <= now {
            let i = self.sockets[0].links.timer_here;
            self.stop_timer(i);
            self.queue(i);
        }
        self.queued
    }

    /// Takes the first out of the queue.
    pub(crate) fn next(&mut self) -> Option<usize> {
        let i = self.head;
        if i == NO {
            return None;
        }
        let links = &mut self.sockets[i].links;
        links.queued = false;
        self.head = links.behind;
        if self.head == NO {
            self.tail = NO;
        }
        self.queued -= 1;
        Some(i)
    }

    /// Those in the queue.
    pub(crate) fn in_queue(&self) -> impl Iterator<Item = &Item<'a>> + '_ {
        let first = Some(self.head).filter(|i| *i != NO);
        core::iter::successors(first, |i| {
            Some(self.sockets[*i].links.behind).filter(|i| *i != NO)
        })
        .filter_map(|i| self.sockets[i].inner.as_ref())
    }

    /// When the first timer runs out.
    pub(crate) fn first_timer(&self) -> Option<Instant> {
        (self.timers > 0).then(|| self.time_at(0))
    }

    /// When the timer at this place of the heap runs out.
    fn time_at(&self, place: usize) -> Instant {
        self.sockets[self.sockets[place].links.timer_here]
            .links
            .runs_out
    }

    fn put_timer(&mut self, place: usize, i: usize) {
        self.sockets[place].links.timer_here = i;
        self.sockets[i].links.timer = place;
    }

    /// It is asked again at that time. It has no timer yet.
    pub(crate) fn start_timer(&mut self, i: usize, at: Instant) {
        debug_assert!(self.sockets[i].links.timer == NO && !self.sockets[i].links.queued);
        self.sockets[i].links.runs_out = at;
        self.timers += 1;
        self.put_timer(self.timers - 1, i);
        self.sort_timer(self.timers - 1);
    }

    fn stop_timer(&mut self, i: usize) {
        let place = self.sockets[i].links.timer;
        if place == NO {
            return;
        }
        self.timers -= 1;
        let last = self.sockets[self.timers].links.timer_here;
        self.sockets[self.timers].links.timer_here = NO;
        self.sockets[i].links.timer = NO;
        if last != i {
            self.put_timer(place, last);
            self.sort_timer(place);
        }
    }

    /// The heap is in order, but for this one.
    fn sort_timer(&mut self, mut place: usize) {
        let i = self.sockets[place].links.timer_here;
        let at = self.sockets[i].links.runs_out;
        while place > 0 && at < self.time_at((place - 1) / 2) {
            let above = (place - 1) / 2;
            self.put_timer(place, self.sockets[above].links.timer_here);
            place = above;
        }
        loop {
            let mut below = 2 * place + 1;
            if below + 1 < self.timers && self.time_at(below + 1) < self.time_at(below) {
                below += 1;
            }
            if below >= self.timers || at <= self.time_at(below) {
                break;
            }
            self.put_timer(place, self.sockets[below].links.timer_here);
            place = below;
        }
        self.put_timer(place, i);
    }
}

/// The table of TCP sockets: those with a peer by both ends, those that listen by their port. It has as many buckets as
/// there are slots, down to a power of two. Whoever can choose the ends of many connections can have them all in one
/// bucket: that is as slow as asking each socket.
#[cfg(feature = "socket-tcp")]
impl<'a> SocketSet<'a> {
    fn buckets(&self) -> usize {
        1 << self.sockets.len().ilog2()
    }

    /// It is looked at again before the table is used. (A connection that ends by a timer is not told of: it stays where
    /// it was, and accepts nothing there.)
    fn may_have_moved(&mut self, i: usize) {
        let links = &mut self.sockets[i].links;
        if !links.moved {
            links.moved = true;
            links.next_moved = self.moved;
            self.moved = i;
        }
    }

    fn leave_table(&mut self, i: usize) {
        let links = self.sockets[i].links;
        if links.bucket == NO {
            return;
        }
        let mut at = self.sockets[links.bucket].links.first;
        if at == i {
            self.sockets[links.bucket].links.first = links.next;
        } else {
            while self.sockets[at].links.next != i {
                at = self.sockets[at].links.next;
            }
            self.sockets[at].links.next = links.next;
        }
        self.sockets[i].links.bucket = NO;
    }

    /// There is a slot more. With the double of what there was, there are more buckets, and all have to move.
    #[cfg(feature = "alloc")]
    fn table_has_grown(&mut self) {
        if !self.sockets.len().is_power_of_two() {
            return;
        }
        for i in 0..self.sockets.len() {
            self.sockets[i].links.first = NO;
            self.sockets[i].links.bucket = NO;
            if self.sockets[i].inner.is_some() {
                self.may_have_moved(i);
            }
        }
    }

    /// Puts everyone where he belongs.
    fn sort_table(&mut self) {
        while self.moved != NO {
            let i = self.moved;
            self.moved = self.sockets[i].links.next_moved;
            self.sockets[i].links.moved = false;
            let ends = match &self.sockets[i].inner {
                Some(Item {
                    socket: Socket::Tcp(socket),
                    ..
                }) => socket.ends(),
                _ => tcp::Ends::None,
            };
            let bucket = match ends {
                tcp::Ends::None => NO,
                tcp::Ends::Port(port) => self.bucket_of_port(port),
                tcp::Ends::Both(local, remote) => self.bucket_of(&local, &remote),
            };
            if bucket != self.sockets[i].links.bucket {
                self.leave_table(i);
                if bucket != NO {
                    self.sockets[i].links.next = self.sockets[bucket].links.first;
                    self.sockets[i].links.bucket = bucket;
                    self.sockets[bucket].links.first = i;
                }
            }
        }
    }

    fn bucket_of_port(&self, port: u16) -> usize {
        self.bucket(mix(0, port.into()))
    }

    fn bucket_of(&self, local: &IpEndpoint, remote: &IpEndpoint) -> usize {
        let mut h = mix(0, u32::from(local.port) << 16 | u32::from(remote.port));
        for end in [local, remote] {
            match end.addr {
                #[cfg(feature = "proto-ipv4")]
                crate::wire::IpAddress::Ipv4(a) => h = mix(h, a.to_bits()),
                #[cfg(feature = "proto-ipv6")]
                crate::wire::IpAddress::Ipv6(a) => {
                    let a = a.to_bits();
                    for shift in [0, 32, 64, 96] {
                        h = mix(h, (a >> shift) as u32);
                    }
                }
            }
        }
        self.bucket(h)
    }

    /// The upper half of a product is the better one.
    fn bucket(&self, h: u32) -> usize {
        (h ^ h >> 16) as usize & (self.buckets() - 1)
    }

    /// The first of the TCP sockets that take a segment between these two ends. `accepts` has the last word: others are
    /// in the same bucket.
    pub(crate) fn find_tcp(
        &mut self,
        local: &IpEndpoint,
        remote: &IpEndpoint,
        can_begin: bool,
        mut accepts: impl FnMut(&tcp::Socket<'a>) -> bool,
    ) -> Option<usize> {
        if self.sockets.is_empty() {
            return None;
        }
        self.sort_table();
        let mut found = NO;
        let listen = can_begin.then(|| self.bucket_of_port(local.port));
        for bucket in [Some(self.bucket_of(local, remote)), listen]
            .into_iter()
            .flatten()
        {
            let mut i = self.sockets[bucket].links.first;
            while i != NO {
                let slot = &self.sockets[i];
                if i < found
                    && let Some(item) = &slot.inner
                    && tcp::Socket::downcast(&item.socket).is_some_and(&mut accepts)
                {
                    found = i;
                }
                i = slot.links.next;
            }
        }
        Some(found).filter(|i| *i != NO)
    }
}

#[cfg(feature = "socket-tcp")]
fn mix(h: u32, word: u32) -> u32 {
    (h.rotate_left(5) ^ word).wrapping_mul(0x9e37_79b1)
}

#[cfg(all(test, feature = "socket-tcp"))]
mod tests {
    use std::vec::Vec;

    use super::*;

    /// Whoever comes and goes leaves nothing in any of the lists.
    #[test]
    fn test_removed_is_in_no_list() {
        let mut set = SocketSet::new(vec![]);
        for n in 0..100 {
            let all: Vec<_> = (0..9)
                .map(|_| {
                    let buffer = || tcp::SocketBuffer::new(vec![0; 8]);
                    let mut socket = tcp::Socket::new(buffer(), buffer());
                    socket.listen(80).unwrap();
                    set.add(socket)
                })
                .collect();
            assert_eq!(set.due(Instant::ZERO), 9);
            while let Some(i) = set.next() {
                set.start_timer(i, Instant::from_millis(n + i as i64));
            }
            set.sort_table();
            assert!(set.sockets.iter().all(|slot| slot.links.bucket != NO));
            for handle in all {
                set.remove(handle);
            }
            assert_eq!((set.sockets.len(), set.timers, set.queued), (9, 0, 0));
            for slot in set.sockets.iter() {
                let links = &slot.links;
                assert_eq!([links.first, links.bucket, links.timer], [NO; 3]);
            }
        }
    }
}
