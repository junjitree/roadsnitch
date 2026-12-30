#!/usr/bin/env python3
"""Print the log the box keeps in its flash, oldest line first.

Needs espflash and the box on USB. The box restarts.
"""

import csv
import pathlib
import subprocess
import tempfile

SECTOR = 4096
BLANK = b"\xff"


def in_order(flash: bytes) -> str:
    """Undo the going round: the oldest text follows the blank sector."""
    sectors = [flash[i : i + SECTOR] for i in range(0, len(flash), SECTOR)]
    used = [not s.startswith(BLANK) for s in sectors]
    for i, (here, after) in enumerate(zip(used, used[1:] + used[:1])):
        if here and not after:
            sectors = sectors[i + 1 :] + sectors[: i + 1]
            break
    return b"".join(sectors).replace(BLANK, b"").decode(errors="replace")


def main() -> None:
    table = pathlib.Path(__file__).with_name("partitions.csv").read_text()
    rows = [[c.strip() for c in row] for row in csv.reader(table.splitlines())]
    offset, size = next(row[3:5] for row in rows if row[0] == "log")
    with tempfile.TemporaryDirectory() as directory:
        file = pathlib.Path(directory, "log.bin")
        command = ["espflash", "read-flash", "--chip", "esp32s3", offset, size, file]
        subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
        print(in_order(file.read_bytes()), end="")


if __name__ == "__main__":
    main()
