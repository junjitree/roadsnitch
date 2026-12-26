#!/usr/bin/env python3
"""Receive the iOS app's log lines over TCP and append them to a file.

The app (ios/Roadsnitch/LogUplink.swift) streams newline-separated lines to
the addresses typed under "Live log" in its settings. Bind this only to a
Tailscale address and, if wanted, the home network's: it accepts anything
sent to it. Several addresses are given comma-separated.

    tools/log-sink.py 100.64.0.1,192.168.1.10 8766 ~/.local/state/roadsnitch/phone.log
"""

import asyncio
import datetime
import logging
import logging.handlers
import pathlib
import sys

# Size at which the log moves to <file>.1, replacing the previous one, so a
# chatty app cannot fill the disk.
MAX_BYTES = 10_000_000


async def main(hosts: list[str], port: int, path: pathlib.Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    handler = logging.handlers.RotatingFileHandler(
        path, maxBytes=MAX_BYTES, backupCount=1, encoding="utf-8"
    )
    handler.setFormatter(logging.Formatter("%(message)s"))
    log = logging.getLogger("roadsnitch-log-sink")
    log.addHandler(handler)
    log.setLevel(logging.INFO)
    log.propagate = False

    def write(line: str) -> None:
        log.info(line)

    async def handle(reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
        peer = writer.get_extra_info("peername")
        now = datetime.datetime.now().isoformat(timespec="seconds")
        write(f"--- {now} connection from {peer[0]} ---")
        try:
            while line := await reader.readline():
                write(line.decode("utf-8", "replace").rstrip("\n"))
        finally:
            writer.close()

    server = await asyncio.start_server(handle, hosts, port)
    async with server:
        await server.serve_forever()


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    asyncio.run(main(sys.argv[1].split(","), int(sys.argv[2]), pathlib.Path(sys.argv[3]).expanduser()))
