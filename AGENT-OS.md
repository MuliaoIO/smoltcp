# The `agent-os` branch

This branch is [smoltcp](https://github.com/smoltcp-rs/smoltcp) at the commit
`95b36a3762def4b824ee073a097108fe432b0246` (upstream's `main` on 2026-12-28, after 0.14.0), and on it, one after the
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

1. `main` is moved forward to upstream's.
2. `agent-os` is rebased onto it, in the same go. A change that upstream has repaired itself is left out, and its line
   below too. `git merge-base main agent-os` has to be the head of `main`: GitHub checks a pull request as it would be
   after a merge, so while `main` is ahead, what is green there is not this branch.
3. When the checks of the open pull request are green, for the very commit that is at its head, the commit gets the
   next tag.
4. Agent OS tries that tag with its own tests, and goes over to it if they are green. If not, it is repaired here and
   gets another tag; the one that was not used stays. What has changed of ours is what this shows:

       git range-diff <old upstream>..<old tag> <new upstream>..<new tag>

## What is changed, and why

Where upstream has an issue about it, its number is given. "RED" says which tests fail when that is taken out again.

| Where | What | Why | RED |
|---|---|---|---|
