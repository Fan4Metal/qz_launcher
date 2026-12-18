"""Builds assets/flags.bin, the country flags shown in the server list.

The flags are the PNG images of flagcdn (https://flagcdn.com), 48x36 pixels,
for every country code of assets/geoip.bin. Flags of countries are in the
public domain; flagcdn serves them free of charge. Run it after geoip.py
when that adds a code; the program needs no network for the flags.

The file, little-endian:
    b"QZFLAG1\\0"            magic
    u16 count               number of flags
    count * (2 bytes code, u32 offset, u32 length), sorted by code
    the PNG files, at their offsets from the end of that table
Codes are upper-case ASCII, as in geoip.bin.
"""

import argparse
import concurrent.futures
import struct
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GEOIP = ROOT / "assets" / "geoip.bin"
OUT = ROOT / "assets" / "flags.bin"
URL = "https://flagcdn.com/48x36/{code}.png"


def codes():
    """The country codes of geoip.bin, without "ZZ" (unknown)."""
    data = GEOIP.read_bytes()
    if data[:8] != b"QZGEO1\0\0":
        sys.exit(f"{GEOIP} is not a QZGEO1 table")
    count = data[12]
    table = [data[13 + 2 * i : 15 + 2 * i].decode("ascii") for i in range(count)]
    return [code for code in table if code != "ZZ"]


def fetch(code):
    url = URL.format(code=code.lower())
    request = urllib.request.Request(url, headers={"User-Agent": "qz_launcher-flags"})
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            data = response.read()
    except urllib.error.HTTPError as error:
        return code, None, f"{url}: {error.code}"
    if not data.startswith(b"\x89PNG"):
        return code, None, f"{url}: not a PNG"
    return code, data, None


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.parse_args()
    flags, missing = {}, []
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        for code, data, error in pool.map(fetch, codes()):
            if data is None:
                missing.append(code)
                print(error)
            else:
                flags[code] = data
    out = bytearray(b"QZFLAG1\0")
    out += struct.pack("<H", len(flags))
    offset = 0
    for code in sorted(flags):
        out += code.encode("ascii") + struct.pack("<II", offset, len(flags[code]))
        offset += len(flags[code])
    for code in sorted(flags):
        out += flags[code]
    OUT.write_bytes(out)
    print(f"{OUT.relative_to(ROOT)}: {len(flags)} flags, {len(out) // 1024} KB")
    if missing:
        print(f"no flag for: {' '.join(missing)}")


if __name__ == "__main__":
    main()
