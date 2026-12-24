"""Run both local push checks with progress on stderr, even while Git is busy."""

import subprocess
import sys
import threading
import time


def main():
    started = time.monotonic()

    def report(message):
        print(f"[pre-push {time.monotonic() - started:.1f}s] {message}", file=sys.stderr, flush=True)

    def heartbeat():
        while not done.wait(10):
            report(f"{stage} still running...")

    # Both scripts need the same ref list. Preserve the old shell hook's
    # trailing-newline handling, including for empty or deletion-only pushes.
    updates = sys.stdin.buffer.read().rstrip(b"\n")
    for stage, script in (
        ("1/2 Repository hygiene and workflow YAML", "tools/ci/check_repository_hygiene.py"),
        ("2/2 Private files and data tables in Git history", "tools/check_public_tree.py"),
    ):
        report(stage)
        done = threading.Event()
        timer = threading.Thread(target=heartbeat, daemon=True)
        timer.start()
        try:
            result = subprocess.run([sys.executable, script, "--pre-push"], input=updates)
        finally:
            done.set()
            timer.join()
        if result.returncode:
            report(f"{stage} failed. Push blocked.")
            return 1
    report("Local checks passed. Returning to Git.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
