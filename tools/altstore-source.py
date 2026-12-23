#!/usr/bin/env python3
"""Write a SideStore/AltStore source listing one build of the app.

Reads the version, bundle ID and privacy keys from the .ipa itself, so the
source always matches what it points at: SideStore refuses an install whose
permissions differ from the source's. Format: AltStore's "Make a Source".

    tools/altstore-source.py Roadsnitch.ipa https://…/Roadsnitch.ipa source.json
"""

import datetime
import json
import pathlib
import plistlib
import sys
import zipfile

ICON_URL = (
    "https://raw.githubusercontent.com/junjitree/roadsnitch/main/"
    "ios/Roadsnitch/Assets.xcassets/AppIcon.appiconset/icon.png"
)
DESCRIPTION = (
    "Now-playing, handlebar controls and turn-by-turn screens on the Honda "
    "CBR650R's TFT dash. Not affiliated with Honda."
)


def info_plist(ipa: pathlib.Path) -> dict:
    with zipfile.ZipFile(ipa) as z:
        names = [
            n
            for n in z.namelist()
            if n.startswith("Payload/") and n.count("/") == 2 and n.endswith(".app/Info.plist")
        ]
        if len(names) != 1:
            sys.exit(f"expected one Payload/*.app/Info.plist in {ipa}, found {names}")
        return plistlib.loads(z.read(names[0]))


def source(ipa: pathlib.Path, download_url: str) -> dict:
    info = info_plist(ipa)
    privacy = {k: v for k, v in info.items() if k.endswith("UsageDescription")}
    return {
        "name": "RoadSnitch",
        "apps": [
            {
                "name": info.get("CFBundleDisplayName", info["CFBundleName"]),
                "bundleIdentifier": info["CFBundleIdentifier"],
                "developerName": "junjitree",
                "localizedDescription": DESCRIPTION,
                "iconURL": ICON_URL,
                "category": "utilities",
                "versions": [
                    {
                        "version": info["CFBundleShortVersionString"],
                        "buildVersion": info["CFBundleVersion"],
                        "date": datetime.datetime.now(datetime.UTC).isoformat(timespec="seconds"),
                        "downloadURL": download_url,
                        "size": ipa.stat().st_size,
                        "minOSVersion": info["MinimumOSVersion"],
                    }
                ],
                # Unsigned builds carry no entitlements; the sideloader's
                # signature adds its own.
                "appPermissions": {"entitlements": [], "privacy": privacy},
            }
        ],
        "news": [],
    }


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    ipa, url, out = pathlib.Path(sys.argv[1]), sys.argv[2], pathlib.Path(sys.argv[3])
    out.write_text(json.dumps(source(ipa, url), indent=2) + "\n", encoding="utf-8")
