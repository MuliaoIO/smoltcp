//! Which sockets are asked, and that none is forgotten that has something to say.

use std::collections::VecDeque;

use super::*;
use crate::iface::SocketHandle;
use crate::iface::SocketStorage;
use crate::socket::tcp;
use crate::socket::tcp::State;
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

const HERE: Ipv6Address = Ipv6Address::new(0xfd00, 0, 0, 0, 0, 0, 0, 1);
const THERE: Ipv6Address = Ipv6Address::new(0xfd00, 0, 0, 0, 0, 0, 0, 2);
const PORT: u16 = 80;

/// A device that has room for so many packets.
struct Wire {
    medium: Medium,
    rx: VecDeque<Vec<u8>>,
    tx: VecDeque<Vec<u8>>,
    room: usize,
}

struct Rx(Vec<u8>);
struct Tx<'a>(&'a mut VecDeque<Vec<u8>>);

impl crate::phy::RxToken for Rx {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

impl TxToken for Tx<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut packet = vec![0; len];
        let r = f(&mut packet);
        self.0.push_back(packet);
        r
    }
}

impl Device for Wire {
    type RxToken<'a> = Rx;
    type TxToken<'a> = Tx<'a>;

    fn receive(&mut self, _: Instant) -> Option<(Rx, Tx<'_>)> {
        Some((Rx(self.rx.pop_front()?), Tx(&mut self.tx)))
    }

    fn transmit(&mut self, _: Instant) -> Option<Tx<'_>> {
        (self.tx.len() < self.room).then_some(Tx(&mut self.tx))
    }

    fn capabilities(&self) -> DeviceCapabilities {
        DeviceCapabilities {
            medium: self.medium,
            max_transmission_unit: 1280,
            ..Default::default()
        }
    }
}

/// One machine, with its sockets.
struct Host<'a> {
    iface: Interface,
    wire: Wire,
    sockets: SocketSet<'a>,
}

fn host<'a>(address: Ipv6Address, medium: Medium, hardware: HardwareAddress) -> Host<'a> {
    let mut wire = Wire {
        medium,
        rx: VecDeque::new(),
        tx: VecDeque::new(),
        room: usize::MAX,
    };
    let mut iface = Interface::new(Config::new(hardware), &mut wire, Instant::ZERO);
    iface.update_ip_addrs(|a| a.push(IpCidr::new(address.into(), 64)).unwrap());
    Host {
        iface,
        wire,
        sockets: SocketSet::new(vec![]),
    }
}

impl Host<'_> {
    fn connect(&mut self, from: u16) -> SocketHandle {
        let mut s = socket();
        s.connect(self.iface.context(), (THERE, PORT), from)
            .unwrap();
        self.sockets.add(s)
    }

    fn listen(&mut self) -> SocketHandle {
        let mut s = socket();
        s.listen(PORT).unwrap();
        self.sockets.add(s)
    }

    fn poll(&mut self, now: Instant) {
        self.iface.poll(now, &mut self.wire, &mut self.sockets);
        self.check(now);
        // All that was due is done, or whoever sleeps until then would not get to sleep.
        let next = self.iface.poll_at(now, &self.sockets);
        assert!(next.is_none_or(|at| at > now), "{next:?} at {now}");
    }

    fn egress(&mut self, now: Instant) {
        self.iface
            .poll_egress(now, &mut self.wire, &mut self.sockets);
    }

    fn ingress(&mut self, now: Instant) {
        self.iface
            .poll_ingress_single(now, &mut self.wire, &mut self.sockets);
    }

    fn state(&self, h: SocketHandle) -> State {
        self.sockets.get::<tcp::Socket>(h).state()
    }

    fn poll_at(&mut self, now: Instant) -> Option<Instant> {
        self.check(now);
        self.iface.poll_at(now, &self.sockets)
    }

    /// Each socket is asked here, and the answer has to be the same as without.
    fn check(&mut self, now: Instant) {
        let said = self.iface.poll_at(now, &self.sockets);
        let inner = &mut self.iface.inner;
        let each = self.sockets.items().filter_map(|item| {
            let at = item.socket.poll_at(inner);
            let near = |a| inner.has_neighbor(&a);
            match item.meta.poll_at(at, near, now) {
                PollAt::Ingress => None,
                PollAt::Time(at) => Some(at),
                PollAt::Now => Some(Instant::ZERO),
            }
        });
        assert_eq!(said, each.min());
    }
}

/// Two of them, and what is on its way.
struct Two<'a> {
    a: Host<'a>,
    b: Host<'a>,
}

fn two<'a>() -> Two<'a> {
    Two {
        a: host(HERE, Medium::Ip, HardwareAddress::Ip),
        b: host(THERE, Medium::Ip, HardwareAddress::Ip),
    }
}

impl<'a> Two<'a> {
    /// Who sends, and who receives.
    fn way(&mut self, back: bool) -> (&mut Host<'a>, &mut Host<'a>) {
        match back {
            false => (&mut self.a, &mut self.b),
            true => (&mut self.b, &mut self.a),
        }
    }

    /// Until neither has more to say.
    fn settle(&mut self, now: Instant) {
        for _ in 0..1000 {
            self.a.poll(now);
            self.b.poll(now);
            if self.a.wire.tx.is_empty() && self.b.wire.tx.is_empty() {
                return;
            }
            self.b.wire.rx.append(&mut self.a.wire.tx);
            self.a.wire.rx.append(&mut self.b.wire.tx);
        }
        panic!("they never stop");
    }

    fn connected(&mut self, from: u16) -> (SocketHandle, SocketHandle) {
        let ends = (self.a.connect(from), self.b.listen());
        self.settle(Instant::ZERO);
        assert_eq!(self.a.state(ends.0), State::Established);
        assert_eq!(self.b.state(ends.1), State::Established);
        ends
    }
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

/// What one connection costs does not depend on how many others there are that have nothing to do.
#[test]
fn test_idle_are_not_asked_what_to_send() {
    let mut costs = vec![];
    for idle in [0, 300] {
        let mut two = two();
        for from in 0..idle {
            two.connected(20_000 + from);
        }
        let (near, far) = two.connected(50_000);
        let now = Instant::from_secs(1);
        let s = two.a.sockets.get_mut::<tcp::Socket>(near);
        s.send_slice(b"hello").unwrap();
        let mut cost = vec![];
        for back in [false, true] {
            let (from, to) = two.way(back);
            cost.push(count(|| from.iface.poll_at(now, &from.sockets)).0);
            cost.push(count(|| from.egress(now)).0);
            cost.push(count(|| from.egress(now)).0);
            assert_eq!(from.wire.tx.len(), 1);
            to.wire.rx.append(&mut from.wire.tx);
            to.ingress(now);
        }
        assert_eq!(two.b.sockets.get::<tcp::Socket>(far).recv_queue(), 5);
        costs.push(cost);
    }
    assert_eq!(costs[0], costs[1], "with none that is idle, and with 300");
}

/// The last word of a connection that is broken off is said, whichever way the socket was taken.
#[test]
fn test_abort_is_told() {
    for all in [false, true] {
        let mut two = two();
        let (near, far) = two.connected(50_000);
        let (other, other_far) = two.connected(50_001);
        assert_eq!(two.a.poll_at(Instant::ZERO), None);
        if all {
            for (_, s) in two.a.sockets.iter_mut() {
                tcp::Socket::downcast_mut(s).unwrap().abort();
            }
        } else {
            two.a.sockets.get_mut::<tcp::Socket>(near).abort();
        }
        assert_eq!(two.a.poll_at(Instant::ZERO), Some(Instant::ZERO));
        two.settle(Instant::ZERO);
        assert_eq!(two.b.state(far), State::Closed);
        let still = if all {
            State::Closed
        } else {
            State::Established
        };
        assert_eq!((two.a.state(other), two.b.state(other_far)), (still, still));
    }
}

/// Somebody who looks at a socket again and again, and does nothing, does not have it send, nor wake.
#[test]
fn test_taken_for_nothing() {
    let mut two = two();
    let (near, _) = two.connected(50_000);
    for _ in 0..3 {
        two.a.sockets.get_mut::<tcp::Socket>(near);
        assert_eq!(two.a.poll_at(Instant::ZERO), None);
        two.a.poll(Instant::ZERO);
        assert!(two.a.wire.tx.is_empty());
    }
}

/// With a device that has room for a packet or two at a time, each gets its turn, however many there are.
#[test]
fn test_each_gets_its_turn() {
    for (n, room) in [(1, 1), (2, 1), (3, 1), (5, 1), (2, 2), (3, 2), (5, 2)] {
        let mut two = two();
        let all: Vec<_> = (0..n).map(|n| two.connected(50_000 + n)).collect();
        // The first one is alone, and there is no room at all.
        two.a.wire.room = 0;
        for (near, _) in &all {
            let s = two.a.sockets.get_mut::<tcp::Socket>(*near);
            // Three full segments, and no more than may go at once.
            s.send_slice(&[7; 3660]).unwrap();
            two.a.egress(Instant::ZERO);
        }
        two.a.wire.room = room;
        let mut from = vec![];
        for _ in 0..n {
            two.a.egress(Instant::ZERO);
            from.extend(two.a.wire.tx.drain(..).map(|p| port(&p)));
        }
        for one in 0..n {
            let times = from.iter().filter(|p| **p == 50_000 + one).count();
            assert_eq!(times, room.min(usize::from(n)), "{n} sockets: {from:?}");
        }
    }
}

fn port(packet: &[u8]) -> u16 {
    let ip = Ipv6Packet::new_checked(packet).unwrap();
    TcpPacket::new_checked(ip.payload()).unwrap().src_port()
}

/// The address a connection has here is taken away. It is over, although nothing has happened to its socket.
#[test]
fn test_address_is_gone() {
    let mut two = two();
    let (near, _) = two.connected(50_000);
    two.a.iface.update_ip_addrs(|a| {
        a.clear();
        a.push(IpCidr::new(THERE.into(), 64)).unwrap();
    });
    two.a.poll(Instant::ZERO);
    assert_eq!(two.a.state(near), State::Closed);
}

/// The same with another interface that has another address. Each of the two has got its address once.
#[test]
fn test_another_interface() {
    let mut two = two();
    let (near, _) = two.connected(50_000);
    let other = Ipv6Address::new(0xfd00, 0, 0, 0, 0, 0, 0, 9);
    two.a.iface = host(other, Medium::Ip, HardwareAddress::Ip).iface;
    two.a.egress(Instant::ZERO);
    assert_eq!(two.a.state(near), State::Closed);
}

/// What is taken out leaves nothing behind: no timer, no entry in the table, and its slot is used again.
#[test]
fn test_removed_leaves_nothing() {
    let mut two = two();
    let (near, _) = two.connected(49_999);
    let mut slot = None;
    for round in 0..200 {
        let one = two.a.connect(50_000);
        assert_eq!(one, *slot.get_or_insert(one));
        two.a.poll(Instant::ZERO);
        assert!(two.a.poll_at(Instant::ZERO) > Some(Instant::ZERO));
        two.a.sockets.remove(one);
        assert_eq!(two.a.poll_at(Instant::ZERO), None);
        two.b.wire.rx.append(&mut two.a.wire.tx);
        if round % 2 == 0 {
            // Its answer comes, and there is nobody any more. That is said to the other end.
            let far = two.b.listen();
            two.settle(Instant::ZERO);
            assert_eq!(two.b.state(far), State::Listen);
            two.b.sockets.remove(far);
        } else {
            two.settle(Instant::ZERO);
        }
    }
    assert_eq!(two.a.state(near), State::Established);
}

/// A slot that is used again while the one before is still in the queue.
#[test]
fn test_slot_is_used_again_at_once() {
    let mut two = two();
    let first = two.a.connect(50_000);
    two.a.sockets.remove(first);
    assert_eq!(two.a.poll_at(Instant::ZERO), None);
    let second = two.a.connect(50_001);
    assert_eq!(first, second);
    two.a.poll(Instant::ZERO);
    let sent: Vec<_> = two.a.wire.tx.iter().map(|p| port(p)).collect();
    assert_eq!(sent, [50_001]);
}

/// The answer to a packet of UDP, as it comes from the other end: from there to here, with this in it.
#[cfg(any(feature = "socket-dns", feature = "socket-dhcpv4"))]
fn answer(from: IpAddress, to: IpAddress, asked: &UdpRepr, data: &[u8]) -> Vec<u8> {
    let udp = UdpRepr {
        src_port: asked.dst_port,
        dst_port: asked.src_port,
    };
    let len = udp.header_len() + data.len();
    let ip = IpRepr::new(from, to, IpProtocol::Udp, len, 64);
    let mut packet = vec![0; ip.buffer_len()];
    ip.emit(&mut packet[..], &ChecksumCapabilities::default());
    udp.emit(
        &mut UdpPacket::new_unchecked(&mut packet[ip.header_len()..]),
        &from,
        &to,
        data.len(),
        |b| b.copy_from_slice(data),
        &ChecksumCapabilities::default(),
    );
    packet
}

/// A name is asked for, and there is no such name. It is not asked for again.
#[test]
#[cfg(feature = "socket-dns")]
fn test_dns_is_answered() {
    use crate::socket::dns;
    let mut a = host(HERE, Medium::Ip, HardwareAddress::Ip);
    let mut s = dns::Socket::new(&[THERE.into()], vec![]);
    s.start_query(a.iface.context(), "example.org", DnsQueryType::Aaaa)
        .unwrap();
    a.sockets.add(s);
    a.poll(Instant::ZERO);
    assert!(a.poll_at(Instant::ZERO) > Some(Instant::ZERO));
    let sent = a.wire.tx.pop_front().unwrap();
    let ip = Ipv6Packet::new_checked(&sent[..]).unwrap();
    let udp = UdpPacket::new_checked(ip.payload()).unwrap();
    let asked = UdpRepr {
        src_port: udp.src_port(),
        dst_port: udp.dst_port(),
    };
    let mut data = udp.payload().to_vec();
    data[2] |= 0x80;
    data[3] = data[3] & 0xf0 | 3;
    a.wire
        .rx
        .push_back(answer(THERE.into(), HERE.into(), &asked, &data));
    a.ingress(Instant::ZERO);
    assert_eq!(a.poll_at(Instant::ZERO), None);
}

/// An offer comes. It is taken at once, and not when the next question would have been due.
#[test]
#[cfg(feature = "socket-dhcpv4")]
fn test_dhcp_offer_is_taken() {
    use crate::socket::dhcpv4;
    let mac = EthernetAddress([2, 0, 0, 0, 0, 1]);
    let server = Ipv4Address::new(10, 0, 0, 1);
    let mut a = host(HERE, Medium::Ethernet, mac.into());
    a.sockets.add(dhcpv4::Socket::new());
    a.poll(Instant::ZERO);
    let is_udp = |p: &Vec<u8>| p[12..14] == [8, 0] && p[23] == 17;
    let sent = a.wire.tx.drain(..).find(is_udp).unwrap();
    assert!(a.poll_at(Instant::ZERO) > Some(Instant::ZERO));
    let sent = DhcpPacket::new_checked(&sent[42..]).unwrap();
    let asked = DhcpRepr::parse(&sent).unwrap();
    let offer = DhcpRepr {
        message_type: DhcpMessageType::Offer,
        server_ip: server,
        server_identifier: Some(server),
        your_ip: Ipv4Address::new(10, 0, 0, 9),
        subnet_mask: Some(Ipv4Address::new(255, 255, 255, 0)),
        lease_duration: Some(1000),
        client_identifier: None,
        parameter_request_list: None,
        max_size: None,
        ..asked
    };
    let mut data = vec![0; offer.buffer_len()];
    offer
        .emit(&mut DhcpPacket::new_unchecked(&mut data))
        .unwrap();
    let ports = UdpRepr {
        src_port: 68,
        dst_port: 67,
    };
    let packet = answer(server.into(), Ipv4Address::BROADCAST.into(), &ports, &data);
    let mut frame = vec![0xff; 6];
    frame.extend([2, 0, 0, 0, 0, 2, 8, 0]);
    frame.extend(packet);
    a.wire.rx.push_back(frame);
    a.ingress(Instant::ZERO);
    assert_eq!(a.poll_at(Instant::ZERO), Some(Instant::ZERO));
    a.poll(Instant::ZERO);
    assert_eq!(a.wire.tx.iter().filter(|p| is_udp(p)).count(), 1);
}

/// It waits for the hardware address of its neighbor. When that is told, it goes on at once, and not a second later.
#[test]
#[cfg(feature = "medium-ethernet")]
fn test_neighbor_is_found() {
    let [mac, other] = [1, 2].map(|n| EthernetAddress([2, 0, 0, 0, 0, n]));
    let mut two = Two {
        a: host(HERE, Medium::Ethernet, mac.into()),
        b: host(THERE, Medium::Ethernet, other.into()),
    };
    let (near, far) = (two.a.connect(50_000), two.b.listen());
    two.a.poll(Instant::ZERO);
    two.b.wire.rx.append(&mut two.a.wire.tx);
    // Asked again too early, as often as you like.
    for ms in 1..5 {
        two.a.poll(Instant::from_millis(ms));
        assert!(two.a.wire.tx.is_empty());
    }
    two.settle(Instant::from_millis(5));
    assert_eq!(two.a.state(near), State::Established);
    assert_eq!(two.b.state(far), State::Established);
}

/// Whose a packet is, is not asked of each socket. Not either when it is nobody's, or begins a connection.
#[test]
fn test_idle_are_not_asked_whose_it_is() {
    let mut two = two();
    for from in 0..300 {
        two.connected(20_000 + from);
    }
    let now = Instant::from_secs(1);
    let mut cost = vec![];
    for listens in [true, false] {
        let far = listens.then(|| two.b.listen());
        let near = two.a.connect(50_000 + u16::from(listens));
        for back in [false, true, false, true] {
            let (from, to) = two.way(back);
            from.egress(now);
            to.wire.rx.append(&mut from.wire.tx);
            if !to.wire.rx.is_empty() {
                cost.push(count(|| to.ingress(now)).0);
            }
        }
        match far {
            Some(far) => assert_eq!(two.b.state(far), State::Established),
            None => assert_eq!(two.a.state(near), State::Closed),
        }
    }
    assert_eq!(cost.len(), 5);
    // Others may be in the same bucket of the table.
    assert!(cost.iter().all(|n| *n < 12), "{cost:?}");
}

/// Several listen at the same port: the first one that is free takes what comes, as ever.
#[test]
fn test_first_that_listens() {
    let mut two = two();
    let far: Vec<_> = (0..4).map(|_| two.b.listen()).collect();
    for (n, h) in far.iter().enumerate() {
        two.a.connect(50_000 + n as u16);
        two.settle(Instant::ZERO);
        assert_eq!(two.b.state(*h), State::Established);
        assert!(
            far[n + 1..]
                .iter()
                .all(|h| two.b.state(*h) == State::Listen)
        );
    }
}

/// Many listen at the same port, for as many connections as may come at once. A segment of a connection that is there is
/// not for them, and they are not asked.
#[test]
fn test_who_listens_is_not_asked_of_a_connection() {
    let mut two = two();
    let before: Vec<_> = (0..300).map(|_| two.b.sockets.add(socket())).collect();
    let (near, far) = two.connected(50_000);
    for h in before {
        two.b.sockets.remove(h);
        assert!(two.b.listen() < far);
    }
    let s = two.a.sockets.get_mut::<tcp::Socket>(near);
    s.send_slice(b"hello").unwrap();
    two.a.egress(Instant::ZERO);
    two.b.wire.rx.append(&mut two.a.wire.tx);
    let (asked, ()) = count(|| two.b.ingress(Instant::ZERO));
    assert!(asked < 12, "{asked}");
    assert_eq!(two.b.sockets.get::<tcp::Socket>(far).recv_queue(), 5);
}

/// A lot of them, that come and go, with a line that loses packets, and a clock that goes on. After each step the
/// interface has to say the same as when it asks each socket: see `check`. And all that was sent arrives.
#[test]
fn test_many_that_do_anything() {
    let mut seed = 7u64;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let (mut lost, mut done, mut broken) = (0, 0, 0);
    for round in 0..12 {
        let mut two = two();
        let mut now = Instant::ZERO;
        let mut from = 20_000;
        // Both ends, how much was sent, how much has arrived.
        let mut open: Vec<(SocketHandle, SocketHandle, usize, usize)> = vec![];
        let mut listening = two.b.listen();
        for step in 0..3000 {
            let last = step > 2000;
            match next(20) {
                0 if open.len() < 40 && !last => {
                    from += 1;
                    let near = two.a.connect(from);
                    let s = two.a.sockets.get_mut::<tcp::Socket>(near);
                    match next(4) {
                        0 => s.set_keep_alive(Some(Duration::from_millis(700))),
                        1 => s.set_ack_delay(Some(Duration::from_millis(10))),
                        _ => {}
                    }
                    // Until it is there nobody else may take the place.
                    for _ in 0..200 {
                        two.settle(now);
                        if two.b.state(listening) == State::Established {
                            break;
                        }
                        now += Duration::from_millis(300);
                    }
                    open.push((near, listening, 0, 0));
                    listening = two.b.listen();
                }
                1 if !open.is_empty() && !last => {
                    let (near, far, ..) = open.swap_remove(next(open.len()));
                    broken += 1;
                    if next(2) == 0 {
                        two.a.sockets.get_mut::<tcp::Socket>(near).abort();
                        two.a.poll(now);
                    }
                    two.a.sockets.remove(near);
                    two.b.sockets.remove(far);
                }
                2..8 if !open.is_empty() && !last => {
                    let n = next(open.len());
                    let (near, _, sent, _) = &mut open[n];
                    let data: Vec<u8> = (*sent..*sent + next(3000)).map(|n| n as u8).collect();
                    let s = two.a.sockets.get_mut::<tcp::Socket>(*near);
                    *sent += s.send_slice(&data).unwrap();
                }
                8..11 if !open.is_empty() => {
                    let n = next(open.len());
                    let (_, far, _, read) = &mut open[n];
                    let s = two.b.sockets.get_mut::<tcp::Socket>(*far);
                    let mut data = [0; 2000];
                    let len = s.recv_slice(&mut data).unwrap();
                    assert!((0..len).all(|n| data[n] == (*read + n) as u8));
                    *read += len;
                }
                11 => now += Duration::from_millis(next(400) as u64),
                12 => {
                    // As a program does that sleeps until it is to be woken.
                    let at = [two.a.poll_at(now), two.b.poll_at(now)];
                    now = at.into_iter().flatten().min().map_or(now, |at| at.max(now));
                }
                _ => {}
            }
            two.a.poll(now);
            two.b.poll(now);
            let Two { a, b } = &mut two;
            let ways = [
                (&mut a.wire.tx, &mut b.wire.rx),
                (&mut b.wire.tx, &mut a.wire.rx),
            ];
            for (from, to) in ways {
                for p in from.drain(..) {
                    if !last && next(20) == 0 {
                        lost += 1;
                    } else {
                        to.push_back(p);
                    }
                }
            }
        }
        for _ in 0..2000 {
            now += Duration::from_millis(100);
            two.settle(now);
            for (_, far, sent, read) in &mut open {
                let s = two.b.sockets.get_mut::<tcp::Socket>(*far);
                while s.can_recv() {
                    *read += s.recv(|b| (b.len(), b.len())).unwrap();
                }
                assert!(read <= sent);
            }
        }
        for (near, _, sent, read) in open {
            assert_eq!(sent, read, "round {round}, {near}");
            done += 1;
        }
    }
    assert!(
        lost > 100 && done > 50 && broken > 50,
        "{lost} {done} {broken}"
    );
}
