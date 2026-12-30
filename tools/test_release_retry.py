#!/usr/bin/env python3
"""Checks for tools/release_retry.py: which failures it re-runs, and when it stops."""
import sys

sys.path.insert(0, __import__("os").path.dirname(__file__))
from release_retry import DROPPED, WAITS, dropped_jobs, releases, retry  # noqa: E402


def job(name, conclusion, *messages):
    return {"id": name, "name": name, "conclusion": conclusion, "messages": list(messages)}


NO_MAC = [job("windows", "success"), job("macos", "cancelled", f"The job {DROPPED} of type hosted"), job("publish", "skipped")]
BROKEN = [job("windows", "failure"), job("macos", "cancelled", f"The job {DROPPED} of type hosted")]


class Fake:
    """A release run that ends each attempt as `attempts` says: "success" or the jobs it failed with."""

    def __init__(self, attempts, overtaken=False, by_hand=False):
        self.attempts, self.late, self.by_hand = attempts, overtaken, by_hand
        self.attempt, self.reruns, self.slept = 1, [], 0

    def sleep(self, seconds):
        self.slept += seconds
        if self.by_hand and seconds == WAITS[0] * 60:
            self.attempt += 1

    def run(self, _):
        end = self.attempts[self.attempt - 1]
        return {"status": "completed", "conclusion": "success" if end == "success" else "failure", "run_attempt": self.attempt}

    def jobs(self, _):
        return self.attempts[self.attempt - 1]

    def overtaken(self, _):
        return self.late

    def rerun(self, _, dropped):
        self.reruns.append([j["name"] for j in dropped])
        self.attempt += 1


def test_dropped_jobs():
    assert [j["name"] for j in dropped_jobs(NO_MAC)] == ["macos"]
    assert dropped_jobs(BROKEN) == []
    assert dropped_jobs([job("macos", "cancelled", "The run was canceled by @someone.")]) == []


def test_releases():
    assert releases({"event": "schedule", "head_branch": "main"})
    assert releases({"event": "push", "head_branch": "v0.48.0"})
    assert not releases({"event": "push", "head_branch": "main"})


def test_retries_until_it_succeeds():
    fake = Fake([NO_MAC, NO_MAC, "success"])
    assert retry(fake, 1, fake.sleep)
    assert fake.reruns == [["macos"], ["macos"]]


def test_gives_up_after_the_last_wait():
    fake = Fake([NO_MAC] * (len(WAITS) + 1))
    assert not retry(fake, 1, fake.sleep)
    assert len(fake.reruns) == len(WAITS)
    # Dropped tries take 15 minutes each and the last build up to 80: all of it fits in the workflow's limit.
    assert fake.slept / 60 + 15 * len(WAITS) + 80 < 355


def test_leaves_real_failures_alone():
    fake = Fake([BROKEN])
    assert retry(fake, 1, fake.sleep)
    assert fake.reruns == []
    fake = Fake([NO_MAC, BROKEN])
    assert retry(fake, 1, fake.sleep)
    assert len(fake.reruns) == 1


def test_never_finishes_an_overtaken_release():
    fake = Fake([NO_MAC], overtaken=True)
    assert retry(fake, 1, fake.sleep)
    assert fake.reruns == []


def test_a_rerun_by_hand_is_not_repeated():
    fake = Fake([NO_MAC, "success"], by_hand=True)
    assert retry(fake, 1, fake.sleep)
    assert fake.reruns == []


if __name__ == "__main__":
    for name, test in list(globals().items()):
        if name.startswith("test_"):
            test()
    print("release_retry: ok")
