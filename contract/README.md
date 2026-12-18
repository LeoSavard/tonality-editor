# The contract's examples

What the server and the phone send each other, as files both sides' tests read (docs/PEER.md, "The rule").

- `phone/`: the phone's examples, copied from tonalite-ios by `dev/peer --contract`, with the commit they came from
  in `SOURCE`. The server's tests read them. Never edited here.
  - `timeline-everything.json`: a timeline with every field the phone writes, in the server's terms.
- `server/`: the server's own examples, written by its tests from its code (`TONALITY_CONTRACT_WRITE=1` writes them
  again after a change that is meant). The phone copies them the same way and its `ContractTests` read them.
