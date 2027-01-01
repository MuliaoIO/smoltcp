# The `agent-os` branch

This branch is [smoltcp](https://github.com/smoltcp-rs/smoltcp) at the commit
`e560112220f1f78fd254abddd433ced7b3fb6259` (upstream's `main` on 2026-12-31, after 0.14.0), and on it, one after the
other, the changes listed below. It is kept for Agent OS.

- **The changes were written by AI agents and reviewed by AI agents.** Each came in by a pull request of this repository,
  with tests that fail without it: its first commit adds the tests, the second one is the change.
- **None of this has been offered to upstream.** smoltcp takes no contributions that were made with a language model
  ([their policy](https://nlnetlabs.nl/llm-policy/)), and that is theirs to decide. `CONTRIBUTING.txt` and the pull
  request template in this tree are upstream's, and say what holds there.
- **The licence is upstream's**, 0BSD (`LICENSE-0BSD.txt`), for the changes too: whoever has a use for something here may
  take it, upstream included.
- A fault in what is listed here is ours. Please do not report it to upstream.

## How the branches lie

- `main` is upstream's `main`. Nothing of ours is ever written there, it is only moved forward.
- `agent-os` is a commit of upstream's with our commits on it, in one straight line without merges. It is rebased when
  upstream moves, so do not build on the branch.
- `agent-os-1` and so on are tags. A tag says that upstream's checks were green for that commit, and that it can always
  be fetched: tags are never moved or removed. Agent OS only takes commits from here that have one. Build on these.

One pull request, from `agent-os` to `main`, is always open as a draft. It is never merged. It shows all that is changed
here, and upstream's checks run on it.

`Cargo.lock` is in the tree, other than upstream, so that the tests are compiled with the same crates each time. A
program that uses smoltcp goes by its own.

    cargo test --locked --lib --features socket-tcp-cubic
    cargo test --locked --test netsim --features _netsim

## When upstream moves

A program looks at upstream each morning, and takes these steps by itself as long as our commits still fit and every
check is green. Where one does not fit, or comes out different, or a check is red, it stops, changes nothing that others
build on, and one of the agents does it by hand.

1. `main` is moved forward to upstream's.
2. `agent-os` is rebased onto it, in the same go. A change that upstream has repaired itself is left out, and its line
   below too. `git merge-base main agent-os` has to be the head of `main`: GitHub checks a pull request as it would be
   after a merge, so while `main` is ahead, what is green there is not this branch.
3. When the checks of the open pull request are green, for the very commit that is at its head, the commit gets the
   next tag.
4. Agent OS tries that tag with its own tests, and goes over to it if they are green. If not, it is repaired here and
   gets another tag; the one that was not used stays. What has changed of ours is what this shows:

       git range-diff <old upstream>..<old tag> <new upstream>..<new tag>

## What it is worth, and where it is slower

Upstream's simulator (`tests/netsim.rs`), set as Agent OS sets smoltcp: CUBIC, `assembler-max-segment-count-128`
(upstream has 32 at most, and is measured with that), no Nagle's algorithm, `set_min_rto` at 200 ms, IP packets of 1280
octets. (IPv4 here, and IPv6 there, which leaves 20 octets less for the data of each.) KB/s for all streams together,
five runs each, upstream's commit against this branch. A stream is 8 MB with a window of 512 KB; 4 MB on the 10 Mbit/s
line and where packets are lost at random; 2 MB and a window of 256 KB on the one with 100 ms. Where nothing is lost at
random, packets are lost only by a queue that is full.

| Mbit/s, there and back | queue | lost at random | one stream: upstream | here | | two streams: upstream | here | |
|---|---|---|---|---|---|---|---|---|
| 36, 20 ms | 64 KB | none | 1996 | 4118 | 2.06 times | 2905 | 4245 | 1.46 times |
| 36, 20 ms | 256 KB | none | 2104 | 4117 | 1.96 times | 3395 | 4245 | 1.25 times |
| 36, 20 ms | 1 MB | none | 3857 | 4118 | 1.07 times | 3638 | 4237 | 1.16 times |
| 36, 50 ms | 64 KB | none | 1036 | 3682 | 3.55 times | 2147 | 3926 | 1.83 times |
| 36, 50 ms | 256 KB | none | 1646 | 3667 | 2.23 times | 2456 | 4110 | 1.67 times |
| 36, 50 ms | 1 MB | none | 3257 | 3740 | 1.15 times | 3791 | 4075 | 1.07 times |
| 200, 20 ms | 64 KB | none | 2537 | 9869 | 3.89 times | 6116 | 16701 | 2.73 times |
| 200, 20 ms | 256 KB | none | 13190 | 17152 | 1.30 times | 10618 | 20902 | 1.97 times |
| 200, 20 ms | 1 MB | none | 13190 | 17152 | 1.30 times | 17954 | 20836 | 1.16 times |
| 200, 100 ms | 64 KB | none | 1035 | 1038 | 1.00 times | 2006 | 2086 | 1.04 times |
| 10, 60 ms | 64 KB | none | 514 | 1111 | 2.16 times | 878 | 1149 | 1.31 times |
| 10, 60 ms | 256 KB | none | 522 | 1045 | 2.00 times | 909 | 1153 | 1.27 times |
| 36, 50 ms | 1 MB | 0.1% | 1617 | 2456 | 1.52 times | 2879 | 3457 | 1.20 times |
| 36, 50 ms | 1 MB | 1% | 348 | 481 | 1.38 times | 650 | 890 | 1.37 times |

**None of the 28 is slower than upstream.**

The runs of one line differ. The slowest of all against upstream's of the same number had 0.74 times as much:
36 Mbit/s, 50 ms, a queue of 1 MB, one stream, 1% lost at random.

Without congestion control, as with the default features, many streams that fill one queue are slower since we ask before
the timer runs out (`patience`, below): on `netsim_multiflow`, with seven sets of seeds, 16 streams by 5 %, 32 by 13 % and
64 by 23 %. Nothing holds them back there, a third of all is lost, and whoever sends all again gets the most. With CUBIC
there is no such difference. Agent OS has CUBIC.

It is a simulator: no line of the real world has been measured for this table.

## What is changed, and why

Where upstream has an issue about it, its number is given. "RED" says which tests fail when that is taken out again.

| Where | What | Why | RED |
|---|---|---|---|
| `tcp/congestion/cubic.rs`, `on_ack` | the window grows by all that an ACK acknowledges, not by one segment of it | one ACK often speaks for several segments, and the window opened many times more slowly then (upstream issue 1275) | `one_ack_for_many_segments_counts_like_many_acks`, `slow_start_works` |
| `tcp.rs`, `gap_to_resend`, `recover`, `resent` | after a loss, the next missing segment goes out for each ACK that goes only part of the way (RFC 6582) | it waited for three more ACKs, or for the timer | `test_without_sack_each_partial_ack_repairs_the_next` |
| `tcp.rs`, `gap_to_resend` | a fast retransmit sends what was sent before and nothing else, and a FIN alone too | it sent octets for which the other end may have no room (upstream issue 1234), and lost a FIN that was alone for good (upstream issue 1276) | `test_fast_retransmit_sends_nothing_new`, `test_fast_retransmit_of_a_fin_alone` |
| `tcp.rs`, `on_sack` | what the other end says it has (SACK, RFC 2018) is kept: sorted, apart, in flight, and as many ranges at most as our receiver keeps, but 32 at least | upstream sends SACK and takes no notice of it (upstream issues 256, 1275). Whoever is there may say anything, and as much of it as he likes | `test_sack_ranges_are_kept_sorted_and_apart`, `test_sack_of_what_is_not_in_flight_is_ignored`, `test_sack_keeps_the_nearest_ranges_when_there_are_too_many`, `test_sack_from_somebody_who_lies` |
| `tcp.rs`, `gaps`, `gap_to_resend` | all that is missing is sent again in one round, each segment once (RFC 6675) | it was one segment for each round trip | `test_sack_repairs_every_gap_in_one_round`, `test_sack_first_gap_is_repaired_whatever_the_window`, `tests/netsim.rs` |
| `tcp.rs`, `pipe`, and no `on_dup_ack` with SACK | what arrived and what is lost is not counted as on the way | otherwise the window is full of what is no longer there, or counts it twice | `test_sack_what_arrived_makes_room_in_the_window`, `test_sack_window_is_not_made_larger_for_what_arrived` |
| `tcp.rs`, `process` | more than three segments behind a gap are a loss, whatever the number of ACKs | ACKs get lost too | `test_sack_one_ack_is_enough_to_see_a_loss` |
| `tcp.rs`, `dispatch` when the timer runs out, and `reset` | forgets what the other end said it has | it may throw that away (RFC 2018, 8) | `test_sack_is_forgotten_when_the_timer_runs_out`, `test_sack_does_not_outlive_the_connection` |
| `tcp.rs`, `process`, the window | an empty segment right behind a window that is full is in order | it is the ACK of one who has filled our window, and what it says still counts | `test_an_ack_right_behind_a_full_window_counts` |
| `tcp.rs`, `highest_sent`, `rewound_from` | an empty ACK carries the number after the last octet ever sent (RFC 9293, 3.10.7.4), also after the timer has gone back to the first that is not acknowledged | it carried the number the timer went back to. The other end has long had that, and drops the ACK unread; when both do so, neither ever moves again (upstream issue 1221) | `test_both_ends_that_lose_all_acks_go_on`, `test_both_ends_go_on_after_the_line_was_cut`, `test_an_empty_ack_has_the_highest_number_that_was_sent` |
| `tcp.rs`, `process`, the payload | nothing that is behind a FIN is read, whether it comes after it or waited for it behind a gap | it was handed over with the rest, before the end: whoever reads up to the end had it in what he takes for the whole (RFC 9293, 3.10.7.4) | `test_data_behind_a_fin_is_not_read`, `test_data_behind_a_fin_that_waited_for_it_is_not_read`, `test_an_ack_with_data_behind_a_fin_counts` |
| `tcp.rs`, `process`, the probe of a closed window | ends when all has arrived, also if the window stays closed | the timer was left running out. With our FIN acknowledged too, an empty ACK went out each time the socket was asked, without end: the other end could keep a processor and the line busy with it (upstream issue 1266, the second of it) | `test_zero_window_probe_ends_with_the_data` |
| `tcp.rs`, `process`, an RST in SYN-RECEIVED | a socket that listened listens again as a new one | it kept what the last connection was told of our window. The first ACK of the next was measured against it, and with numbers chosen for it that panicked (upstream issue 1266, the first of it) | `test_syn_received_rst_forgets_the_window_it_offered` |
| `tcp.rs`, `process`, a FIN behind what the window cuts off | it is not taken, and comes again with what was cut off | the octets were dropped and the FIN was taken: whoever read up to the end had less than was sent, and no error. The end of a window may move back by what its scale rounds off, so two ends that do what they should can get there (upstream issue 1228) | `test_a_fin_behind_data_that_the_window_cuts_off_is_not_taken` |
| `tcp.rs`, `gap_to_resend`, `resent_at`, and `process` | with SACK, only what is known to be missing is sent again, and an ACK that knows of no gap tells of no loss (RFC 6675, 2) | what was still on its way went twice, and brought ACKs that looked like the next loss | `test_sack_what_is_on_its_way_is_not_sent_again`, `test_sack_an_ack_that_knows_of_no_gap_tells_of_no_loss` |
| `tcp.rs`, `Reduction` | while losses are being repaired, as much goes as arrives (Proportional Rate Reduction, RFC 9937) | all that the losses made room for went at once, into the queue that had just been full | `test_sack_repairs_no_faster_than_segments_arrive`, `test_reduction_is_spread_over_all_that_arrives`, `test_sack_an_empty_ack_takes_no_room`, `netsim_queue_filled_by_oneself` |
| `tcp.rs`, `more_is_lost`, `tail_lost` | when what was sent again has arrived, and what was sent before it has not, that is lost too (RFC 8985, without a time for each segment) | nothing arrives behind a tail that is lost as a whole, so no SACK tells of it: it waited for the timer | `test_sack_a_lost_tail_is_repaired_without_the_timer` |
| `tcp.rs`, `more_is_lost`, `round` | when more than three segments have arrived that were sent after the repair, what is still missing was lost again (RFC 8985) | each segment was sent again once, and then waited for the timer | `test_sack_a_segment_lost_twice_is_repaired_without_the_timer`, `test_sack_a_later_segment_lost_twice_is_repaired_without_the_timer`, `netsim_queue_filled_by_oneself` |
| `tcp.rs`, `patience`, `to_ask`, `asked`, `ran_out`, `on_ask` | when nothing new has been acknowledged for about two round trips, one segment goes once more to ask what has arrived (Tail Loss Probe, RFC 8985, 7) | the ACK that spoke for all was lost, or the last segments were: nothing else comes that would tell, and both ends wait for a timer that may be a hundred times as long as the line | `test_asks_when_the_ack_of_all_is_lost`, `test_asks_when_the_last_segments_are_lost`, `test_asks_with_one_that_was_alone`, `test_asks_with_a_fin_that_was_alone`, `test_a_gap_that_stays_is_a_loss`, `test_asks_with_the_first_while_losses_are_repaired`, `test_asks_once`, `test_asks_once_when_told_that_the_first_arrived`, `test_asks_once_when_the_ack_ends_in_what_arrived`, `test_asks_once_with_an_empty_segment`, `test_does_not_ask_after_the_timer_has_run_out`, `test_does_not_ask_until_all_was_sent_again`, `test_to_ask_is_not_to_send_less`, `test_learns_that_the_line_is_slower`, `test_does_not_ask_if_the_answer_would_be_late`, `netsim_one_ack_for_all` |
| `tcp.rs`, `on_progress` | when the first answer after the timer ran out takes as long as the line did before, the timer is set back to what it was | what goes again is not measured, and after an outage all goes again: with the timer doubled up to a minute, each segment that got lost then was waited for so long. A connection stood still for minutes on a line that had long been whole | `test_the_timer_is_set_back_after_an_outage`, `test_the_timer_learns_that_the_line_is_slower`, `test_the_timer_is_not_set_back_if_the_line_is_slower`, `test_rtt_estimator_is_set_back_each_time`, `test_rtt_estimator_counts_from_what_is_answered` |
| `tcp.rs`, `process`, LAST-ACK | with data still in front of the FIN, an ACK of nothing new is one like any other | it was answered and forgotten: a window that opened again was not seen, nor what a SACK told of, and the timer had to do both | `test_last_ack_goes_on_when_the_window_opens_again`, `test_last_ack_repairs_what_got_lost` |
| `tcp/congestion/cubic.rs`, `set_mss` | a connection begins with ten segments (RFC 6928) | it was 2048 octets, less than two segments of the usual size, and all that is short was waiting for round trips | `begins_with_ten_segments` |
| `tcp/congestion/cubic.rs`, `on_ack` | slow start ends at `ssthresh`, also within one ACK | one ACK may speak for many segments, most of all after a timeout, and all of them took the window past it | `slow_start_ends_at_ssthresh` |
| `tcp.rs`, `room_for_new` | if there is more to send than there is room for, only whole segments go (RFC 9293, 3.8.6.2.1) | both windows move on by a few octets with each ACK, and with Nagle's algorithm off each time these few went as a segment of their own | `test_a_window_that_grows_by_a_little_is_no_reason_for_a_short_segment`, `test_a_window_that_opens_by_a_little_is_no_reason_for_a_short_segment`, `netsim_queue_filled_by_oneself` |
| `tcp.rs`, `dispatch`, and `tcp/congestion/cubic.rs`, `on_handshake_rto` | a SYN that got lost is no congestion; one segment to begin with only after the second (RFC 5681, 3.1, as Linux has it) | slow start ended at two segments then, before any data had been sent: a connection whose first packet got lost stayed slow | `test_a_lost_handshake_is_not_congestion`, `netsim_lost_syn`, `begins_with_ten_segments` |
| `gen_config.py`, `Cargo.toml`; `tcp.rs`, `SACKED_RANGES` | there may be 128 holes, for the receiver and for the sender | it ended at 32: beyond that, what had arrived was thrown away or forgotten, and sent once more | `netsim_nothing_crosses_twice` |
| `iface/socket_set.rs`, `add` | an empty slot names the next one, and the set knows the first | it looked at each slot until it found an empty one | `test_add_does_not_look_at_each_slot`, `test_storage_that_is_brought` |
| `iface/socket_set.rs`, `touch`, `due`, `start_timer`; `iface/interface/mod.rs`, `socket_egress`, `poll_at` | only a socket that something has happened to is asked what it has to send, or one whose timer has run out; and whoever finds the device full is the first the next time | each one was asked for each packet: a thousand idle connections made a busy one many times slower. And the first of them could keep all others from sending | `test_idle_are_not_asked_what_to_send`, `test_each_gets_its_turn`; for whoever would be forgotten, all others of `iface/interface/tests/sockets.rs` |
| `iface/interface/mod.rs`, `handle_link_change` | it says that all sockets have to be asked | upstream goes through them all at each poll, and here whoever is not named is not asked. What it does while losses are being repaired here nobody has looked at, and Agent OS does not use it | `test_handle_link_change` |
| `iface/socket_set.rs`, `find_tcp`, `sort_table`; `tcp.rs`, `ends` | the socket of a TCP segment is found by its ends, in a table | each one was asked whether it is its own, for each segment that came | `test_idle_are_not_asked_whose_it_is`, `test_who_listens_is_not_asked_of_a_connection`, `test_first_that_listens`, `test_removed_is_in_no_list` |
