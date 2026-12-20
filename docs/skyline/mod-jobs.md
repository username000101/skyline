# Decision · Preserve Horizon hooks and add optional compute jobs

Accepted architecture. The job API is a proposal for implementation.
Existing mods keep their hook signatures, delivery points and order
within each owner. This decision covers source semantics. Rebuild and
check each mod against the target Horizon SDK and game version.

## What exists

* The [hook catalog](../../crates/horizon-mod-api-gen/src/catalog.rs)
  distinguishes Listen, Cancel, Collect and Replace. An incoming
  [damage hook](../../crates/horizon-mod-vocab/src/hooks/entity_leave_level.rs)
  can cancel the hit or change reductions before knockback. A later
  listener may change an earlier answer. Waiting on a future here would
  stall the owner. Applying a late veto could duplicate side effects.
  Even a listener can use the live host and observe ordering.
* [Scheduled tasks](../../crates/horizon-client/src/game/modding/scheduled_tasks.rs)
  target the global server, an entity or a chunk. They run in due tick
  and task order on the owner, which can change during migration. Zero
  delay means next tick. Regional owners can already run concurrently.
  Keep the existing queue, cancellation and limit of 4096 pending tasks
  per mod separate from compute capacity.
* [Owned values](../../crates/horizon-mod-vocab/src/world/snapshots.rs)
  are a useful transport precedent. The [Wasm runtime](../../crates/horizon-mod-wasm/src/runtime.rs)
  disables guest threads and shared memory. Keep those restrictions.
* [Creature scheduling](../../crates/horizon-client/src/game/mobs/creatures/mod.rs)
  bypasses shared work and adaptive trials when native mods are registered.
  [Ground navigation](../../crates/horizon-client/src/mobs/nav/routes.rs)
  also rejects live mob hooks. These guards stay until isolation is proven.

## Options

| Option | Observable order and compatibility | Parallel work and cost |
|---|---|---|
| Replace hooks with async handlers | Breaks existing callers and forces a rule for every late response. Cancel, Collect and Replace still require ordered answers. | Awaiting handlers on the tick path can add stalls and deadlocks. |
| Keep hooks and delayed tasks only | Existing semantics and ownership remain intact. | Expensive per-owner work continues to consume the tick budget. |
| Add opt-in compute alongside hooks | Existing callbacks remain ordered. A new capability negotiates availability per job kind. | Pure work can overlap. Snapshots, validation and backpressure add measurable cost. |

Choose the third option. Share one host scheduler and one authoritative
commit path. Start with a host-defined batch of moving-assembly contact
queries. A mod supplies owned bounds and stable IDs. The engine returns
ordered candidate IDs. The owner resolves actual contacts with the live
collision rules. This gives native and Wasm mods the same initial path
without running arbitrary callbacks on engine workers.

## Execution contract

1. At a defined phase the owner checks the capability, derives the read
   set and captures immutable data. Include world epoch, dimension,
   owner generation, entity identity and generation, section and registry
   revisions, logical tick, phase, mod identity and submission sequence.
   Never lend a live host, callback borrow or shared RNG to workers.
2. Admit jobs against per-mod and global limits on queued jobs, retained
   bytes, work and output. Bound the engine pool, share fairly with chunk
   work and prohibit nested blocking waits. On saturation, use the same
   ordered implementation for required work. Optional previews may drop.
3. Return owned proposals to the owner. At the original logical point,
   validate the complete read set including neighbor sections, identity,
   current ownership and intervening hook writes. Apply once in existing
   turn, hook and submission order. A miss, late completion, panic or
   conflicting write uses ordered recomputation. Ignore late duplicates.
   Completion timing must never decide gameplay, RNG or callback order.
4. Cancel on unload, disconnect, mod reload and world close. Invalidate
   old owner tokens on transfer and recompute required work at the new
   owner. Cross-owner writes keep the current ordered route. No worker
   commits to multiple regions. Preserve 20 logical TPS.
5. Unknown hooks retain conservative dispatch. Narrow the global
   exclusion only after tracking actual phase subscriptions and
   validating access through the host. A native declaration alone cannot
   prove purity. Evaluate arbitrary mod-authored compute separately.

## Prototype exit criteria

Compare forced ordered, existing hooks only, inert mod, canceling damage
listener and opted-in contact jobs on 1, 4 and 8 lanes. Exercise native
and Wasm transport, random completion order, timeout, saturation, panic,
reload, stale terrain, entity migration and ID reuse. Compare callbacks,
RNG, health, velocities and final world changes every tick. Require
exactly-once effects and bounded retained memory. Record bytes copied,
queue wait, rejection and fallback counts, owner time and p95/p99/max
over the same 3000-tick workload. Keep opt-in until both correctness
and an end-to-end benefit over the ordered implementation are measured.
