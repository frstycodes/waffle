#!/usr/bin/env python3
"""Finishes a release whose build GitHub dropped. When no hosted machine is free, GitHub cancels the waiting job after
about 15 minutes ("The job was not acquired by Runner"), which leaves the release a draft. This re-runs that job, with
a longer wait each time, until the release run succeeds or the waits run out. Finished builds are kept.

A run with any other failure is left alone, and so is one that a later release run has overtaken: publishing marks a
release as the latest, so finishing an old one afterwards would put the older version back.

Run in CI by .github/workflows/release-retry.yml as `python3 tools/release_retry.py --repo owner/name --run ID`.
"""
import argparse
import json
import subprocess
import sys
import time

# Minutes before each re-run. With 15 minutes per dropped try and a build of up to 80, this stays inside the 6 hours a
# hosted job may last.
WAITS = [10, 20, 30, 45, 60]
POLL_SECONDS = 60
DROPPED = "was not acquired by Runner"


class GitHub:
    def __init__(self, repo):
        self.repo = repo

    def call(self, path, *flags):
        """One API request, tried a few times: over hours of waiting, some will fail."""
        for pause in (10, 60, 300, None):
            out = subprocess.run(["gh", "api", f"repos/{self.repo}/{path}", *flags], capture_output=True, text=True)
            if out.returncode == 0:
                return json.loads(out.stdout or "null")
            print(f"{path}: {out.stderr.strip()}", file=sys.stderr, flush=True)
            if pause is None:
                sys.exit(f"::error::GitHub refused {path}")
            time.sleep(pause)

    def run(self, run_id):
        return self.call(f"actions/runs/{run_id}")

    def jobs(self, run_id):
        """The latest attempt's jobs, each cancelled one with the messages GitHub left on it."""
        jobs = self.call(f"actions/runs/{run_id}/jobs?per_page=100")["jobs"]
        for job in jobs:
            cancelled = job["conclusion"] == "cancelled"
            job["messages"] = [a["message"] for a in self.call(f"check-runs/{job['id']}/annotations")] if cancelled else []
        return jobs

    def overtaken(self, run):
        """Whether the same workflow has started another run since that wasn't cancelled."""
        runs = self.call(f"actions/workflows/{run['workflow_id']}/runs?per_page=20")["workflow_runs"]
        return any(r["run_number"] > run["run_number"] and r["conclusion"] != "cancelled" and releases(r) for r in runs)

    def rerun(self, run_id, dropped):
        one = f"actions/jobs/{dropped[0]['id']}/rerun"
        self.call(one if len(dropped) == 1 else f"actions/runs/{run_id}/rerun-failed-jobs", "-X", "POST")


def releases(run):
    """Whether a run publishes a release: the nightly, or a pushed `v*` tag, but not a push to main."""
    return run["event"] != "push" or run["head_branch"].startswith("v")


def dropped_jobs(jobs):
    """The jobs GitHub found no machine for, or none when something else went wrong too."""
    bad = [j for j in jobs if j["conclusion"] not in (None, "success", "skipped", "neutral")]
    dropped = [j for j in bad if j["conclusion"] == "cancelled" and any(DROPPED in m for m in j["messages"])]
    return dropped if len(dropped) == len(bad) else []


def finished(github, run_id, sleep):
    """The run once it has ended."""
    while (run := github.run(run_id))["status"] != "completed":
        sleep(POLL_SECONDS)
    return run


def retry(github, run_id, sleep=time.sleep):
    """True when the release needs nothing more from here, False when it was still dropped after the last wait."""
    for wait in [*WAITS, None]:
        run = finished(github, run_id, sleep)
        if run["conclusion"] == "success":
            print("The release run succeeded.")
            return True
        dropped = dropped_jobs(github.jobs(run_id))
        if not dropped:
            print("Not a dropped job, so nothing to retry.")
            return True
        if wait is None:
            return False
        print(f"No machine for {', '.join(j['name'] for j in dropped)}. Trying again in {wait} minutes.", flush=True)
        sleep(wait * 60)
        if github.overtaken(run):
            print("A later release run has started, so this one stays a draft.")
            return True
        # Someone may have re-run it by hand during the wait.
        now = github.run(run_id)
        if now["status"] == "completed" and now["run_attempt"] == run["run_attempt"]:
            github.rerun(run_id, dropped)
            # The run still reads as completed for a moment after the request.
            sleep(POLL_SECONDS)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--run", required=True)
    args = ap.parse_args()
    if not retry(GitHub(args.repo), args.run):
        sys.exit(f"::error::GitHub had no machine after {len(WAITS)} retries, so the release is still a draft")


if __name__ == "__main__":
    main()
