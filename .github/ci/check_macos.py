"""Check both Mach-O deployment targets against the mounted app's promise."""

import plistlib
import re
import subprocess
import sys
from pathlib import Path


def version(value):
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+){0,2}", value):
        raise ValueError(f"Invalid macOS version {value!r}")
    major, minor, patch, *_ = [*map(int, value.split(".")), 0, 0]
    return major, minor, patch


def check_target(arch, commands, minimum):
    # Older Intel targets use LC_VERSION_MIN_MACOSX instead of LC_BUILD_VERSION.
    for block in commands.split("Load command "):
        if re.search(r"^\s*cmd LC_BUILD_VERSION\s*$", block, re.M):
            field = "minos"
        elif re.search(r"^\s*cmd LC_VERSION_MIN_MACOSX\s*$", block, re.M):
            field = "version"
        else:
            continue
        match = re.search(rf"^\s*{field}\s+(\S+)", block, re.M)
        if match:
            target = match[1]
            if version(target) > version(minimum):
                raise ValueError(f"{arch} requires macOS {target}, bundle advertises {minimum}")
            return target
    raise ValueError(f"No macOS deployment target found for {arch}")


def main(app):
    contents = app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    binary = contents / "MacOS" / info["CFBundleExecutable"]
    minimum = info["LSMinimumSystemVersion"]
    architectures = ("arm64", "x86_64")
    subprocess.run(["lipo", binary, "-verify_arch", *architectures], check=True)
    for arch in architectures:
        commands = subprocess.check_output(["otool", "-arch", arch, "-l", binary], text=True)
        target = check_target(arch, commands, minimum)
        print(f"{arch} deployment target {target}, bundle minimum {minimum}")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
