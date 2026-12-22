# Resuming Skyline on a new machine

Use `codex/skyline` for Java 26.4.1 (protocol 779, DataVersion 5141).
The 26.4.1 candidate and resource worktrees are merged. The local
lightweight tag `skyline-26.3-baseline` points to
`4b107e56a5d648d29da4e32f4e4c7061d579ec24`. If absent after cloning,
recreate it with `git tag skyline-26.3-baseline 4b107e56a5`.

## Fresh checkout

1. Follow [native build prerequisites](../native-client.md) and install
   Python 3 and JDK 25. Run `git config core.hooksPath .githooks`.
2. Regenerate resources from the pinned release. Leave the old machine's
   `target/`, `.local/`, worktree metadata and Python caches behind.
   The version store contains absolute paths. Use a fresh private
   `HORIZON_VERSIONS` for [future ports](version-ports.md).
3. From the repository root, set `MC_DIR` to a launcher directory with
   the pinned client and assets, and `SERVER_JAR` to the official 26.4.1
   server jar. See [import options](../native-client.md) for split Prism
   layouts. The asset index number alone did not identify the right file
   on the previous host.

```sh
cargo run --locked --release -p horizon-prepare -- --root "$PWD" --prepare --minecraft-dir "$MC_DIR" --server-jar "$SERVER_JAR"
python3 -m unittest tests.test_skyline_bench tests.test_skyline_port tests.test_version_port tests.test_port_regen tests.test_port_report tests.test_port_harness tests.test_port_publish
```

## First measurements

Start with a clean checkout. Use fresh output directories for each run.
Check ordered and parallel trajectories before timing. The second command
disables per-tick audit hashing and includes an ordered control.

```sh
python3 tools/skyline_soak.py target/skyline/new-host-audit --convoy --workers 8 4 1 --audit
python3 tools/skyline_soak.py target/skyline/new-host-timing --convoy --workers 8
```

For a version comparison, prepare 26.3 separately in a detached worktree
at the baseline tag. Follow the [paired release procedure](versions-4b107e5-b1c0943.md)
on the same host. Compare ticks 1–355 and 356–3000 separately. Keep the
1090–1329 interval as a diagnostic. Check the [late tick results](late-ticks-b1c0943.md)
before changing scheduler thresholds. If a crash recurs, capture a stack
trace and the exact binary revision. Once the baseline is stable, profile
chunk streaming while the factory simulation runs.
