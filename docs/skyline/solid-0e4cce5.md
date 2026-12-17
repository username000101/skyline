# Solid slot filtering · 0e4cce5

The [creature loop](../../crates/horizon-client/src/game/mobs/creatures/borrowed_tick.rs)
updates the [grid](../../crates/horizon-client/src/mobs/seen_grid.rs) after
publishing each mob's new bounds. With at least 24 potentially solid slots,
[entity collision lookup](../../crates/horizon-client/src/mobs/living.rs)
uses the swept area and grid reach to reject distant columns before reading
the corresponding snapshot rows. It retains the original slot order and
checks species, bounds and vehicle relationships on the survivors.
Small lists, missing grids and rejected query ranges retain the original
scan. No new index or per-tick allocation is required.

## Choosing the path

A temporary Rust release driver against `5a8976f` compared 1,500 swept
box queries using the real grid and synthetic padded rows. Times are µs
per batch, the upper median of twelve batches on a Ryzen 7 5700G.
Each batch rotated which implementation ran first. Ordered hit checksums
matched. These numbers guide the threshold and do not predict tick savings.

| Square side | Solids | List | Filter slots | Query whole grid | Dedicated solid grid |
|---:|---:|---:|---:|---:|---:|
| 112 | 8 | 58 | 47 | 258 | 86 |
| 112 | 24 | 129 | 83 | 267 | 91 |
| 112 | 48 | 276 | 142 | 284 | 105 |
| 112 | 192 | 903 | 280 | 239 | 118 |
| 32 | 48 | 234 | 169 | 991 | 147 |
| 8 | 8 | 59 | 68 | 2988 | 108 |
| 8 | 48 | 234 | 198 | 3166 | 241 |
| 8 | 768 | 5771 | 6402 | 8254 | 5099 |

Use the [grid experiment's](grid-b9aa4e0.md) u32 generator reset to 1234.
Scale x and z to the centered square, give each row a unit box at y=64,
a solid flag and 704 bytes of padding. Slot i is solid if
`(i * solids) % 1500 < solids`. Expand each query by (0.25, −0.08, 0),
exclude self and check exact overlap. The dedicated grid includes a rebuild
but no cost for moving entries mid-tick. It merits separate testing for
large dispersed populations. Very dense groups can regress with filtering.

## Release controls

Compare `e577488` with `0e4cce5` using [the plain contact build](contacts-c534ac4.md)
and the flat control. Windows x64, rustc 1.100.1, Cargo release. Candidate
SHA-256 `ecee97c874bc52c4103c85016c7ee101e5ddcf367091c6623cf98716e7e3965d`.
Use the [runner's](benchmarks.md) mob settings. Rotate worker counts left
each round for four rounds. Run the old binary first on the first two
pairs, then the new one first on the remaining pairs. Flip order each
round and repeat the series in reverse pair order. Times below are medians
of 40 repeat means in ms. Wins compare eight paired process medians.

| Scene | Lanes | Before | After | Change | Wins |
|---|---:|---:|---:|---:|---:|
| Contacts | 1 | 10.714 | 10.423 | −2.72% | 8/8 |
| Contacts | 2 | 10.807 | 10.553 | −2.35% | 7/8 |
| Contacts | 4 | 10.685 | 10.517 | −1.58% | 6/8 |
| Contacts | 8 | 10.768 | 10.566 | −1.87% | 5/8 |
| Flat | 1 | 10.594 | 10.256 | −3.19% | 3/8 |
| Flat | 8 | 10.295 | 10.327 | +0.31% | 4/8 |

All 320 contact repeats ended at 1,500 mobs with digest `bbf60ccb1bf8fa05`,
3,792 stops and 48 steps. All 160 flat repeats ended at 1,495 mobs with
digest `c86906415f925c1f`. Individual contact pairs ranged from −19.5%
to +21.0%. The contact median fell at every setting, with the most
consistent paired results at one and two lanes. The flat fixture has no
solid slots and showed no consistent effect. The resource-backed test
checks slot order after a cross-chunk move and a 1,000-block fallback sweep.
