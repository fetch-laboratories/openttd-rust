#!/usr/bin/env python3
"""Run every tools/test-*.py in name order and stop at the first failure.

Quick's Python job runs this; preflight runs each file as a step of its own
instead (#1170).
"""

import subprocess
import sys

import quick_workflow


def main() -> int:
    for test in quick_workflow.tool_tests():
        print(f"Running {test.relative_to(test.parents[1])}", flush=True)
        if code := subprocess.run([sys.executable, str(test)], check=False).returncode:
            return code
    return 0


if __name__ == "__main__":
    sys.exit(main())
