"""Rebuild the checked-in Windows icon from the Slint window mark using librsvg."""
from pathlib import Path
import struct
import subprocess

HERE = Path(__file__).resolve().parent
SIZES = (16, 32, 48, 64, 96, 128, 256)


def main():
    source = HERE.parent / "ui/icons/launcher.svg"
    directory = bytearray(struct.pack("<HHH", 0, 1, len(SIZES)))
    images = bytearray()
    for size in SIZES:
        image = subprocess.check_output(["rsvg-convert", "-w", str(size), source])
        offset = 6 + 16 * len(SIZES) + len(images)
        # ICO stores 256 as zero in its single-byte dimension fields.
        dimension = size % 256
        directory.extend(struct.pack("<BBBBHHII", dimension, dimension, 0, 0,
                                     1, 32, len(image), offset))
        images.extend(image)
    (HERE / "launcher.ico").write_bytes(directory + images)


if __name__ == "__main__":
    main()
