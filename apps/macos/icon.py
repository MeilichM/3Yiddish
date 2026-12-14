"""Regenerate the Finder icon from the window artwork with librsvg."""
from pathlib import Path
import struct
import subprocess

HERE = Path(__file__).resolve().parent
# Normal and Retina representations for each logical Finder size.
SIZES = {
    16: (b"icp4", b"ic11"),
    32: (b"icp5", b"ic12"),
    128: (b"ic07", b"ic13"),
    256: (b"ic08", b"ic14"),
    512: (b"ic09", b"ic10"),
}


def chunk(kind, payload):
    return struct.pack(">4sI", kind, len(payload) + 8) + payload


def main():
    source = HERE.parent / "ui/icons/launcher.svg"
    entries = []
    for size, kinds in SIZES.items():
        for scale, kind in enumerate(kinds, 1):
            png = subprocess.check_output(["rsvg-convert", "-w", str(size * scale), source])
            entries.append(chunk(kind, png))
    toc = chunk(b"TOC ", b"".join(entry[:8] for entry in entries))
    (HERE / "3Yiddish.icns").write_bytes(chunk(b"icns", toc + b"".join(entries)))


if __name__ == "__main__":
    main()
