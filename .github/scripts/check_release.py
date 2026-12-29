"""Reject local user profile paths without printing personal data."""
import re
import sys
from pathlib import Path


def contains_profile_path(data):
    pattern = r"(?:[a-z]:[/\\]users|/home|/users)[/\\][^/\\\x00\r\n]{1,128}[/\\]"
    if re.search(pattern.encode("ascii"), data, re.IGNORECASE):
        return True
    return any(
        re.search(pattern, data[offset:].decode("utf-16-le", errors="replace"), re.IGNORECASE)
        for offset in (0, 1)
    )


if __name__ == "__main__":
    if contains_profile_path(Path(sys.argv[1]).read_bytes()):
        sys.exit("Build contains a local user profile path. Check path remapping.")
