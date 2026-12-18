"""Builds assets/geoip.bin, the IPv4-to-country table the server list uses.

The source is DB-IP's "IP to Country Lite" (CC BY 4.0, updated monthly):
https://db-ip.com/db/download/ip-to-country-lite. Run it now and then to
pick up a newer month; the program needs no network for it.

The file, little-endian:
    b"QZGEO1\\0\\0"          magic
    u32 count               number of ranges
    u8  codes               number of country codes
    codes * 2 bytes         the codes, ASCII ("ZZ" is unknown)
    count * u32             first address of each range, ascending
    count * u8              index of the range's code
A range runs up to the next one's first address; DB-IP's ranges cover the
whole IPv4 space, and neighbours of one country are merged.
"""

import argparse
import datetime
import gzip
import io
import struct
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "geoip.bin"
URL = "https://download.db-ip.com/free/dbip-country-lite-{month}.csv.gz"


def months():
    """This month and the one before (a new month's file may be late)."""
    today = datetime.date.today()
    first = today.replace(day=1)
    previous = (first - datetime.timedelta(days=1)).replace(day=1)
    return [first.strftime("%Y-%m"), previous.strftime("%Y-%m")]


def download():
    for month in months():
        url = URL.format(month=month)
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "qz_launcher-geoip"})
            with urllib.request.urlopen(request, timeout=120) as response:
                data = response.read()
            print(f"downloaded {url} ({len(data) // 1024} KB)")
            return month, data
        except Exception as error:  # noqa: BLE001 - try the previous month
            print(f"{url}: {error}")
    sys.exit("no DB-IP file could be downloaded")


def ipv4(text):
    a, b, c, d = (int(part) for part in text.split("."))
    return (a << 24) | (b << 16) | (c << 8) | d


def build(data):
    starts, codes = [], []
    previous_end = None
    for line in io.TextIOWrapper(gzip.GzipFile(fileobj=io.BytesIO(data)), encoding="ascii"):
        first, last, code = line.strip().split(",")
        if ":" in first:
            continue
        start, end = ipv4(first), ipv4(last)
        if previous_end is not None and start != previous_end + 1:
            # A hole in the data: unknown until the next range.
            starts.append(previous_end + 1)
            codes.append("ZZ")
        if codes and codes[-1] == code:
            previous_end = end
            continue
        starts.append(start)
        codes.append(code)
        previous_end = end
    table = sorted(set(codes))
    if len(table) > 255:
        sys.exit(f"{len(table)} codes do not fit in a byte")
    index = {code: i for i, code in enumerate(table)}
    out = bytearray(b"QZGEO1\0\0")
    out += struct.pack("<IB", len(starts), len(table))
    for code in table:
        out += code.encode("ascii")
    out += struct.pack(f"<{len(starts)}I", *starts)
    out += bytes(index[code] for code in codes)
    return bytes(out), len(starts), len(table)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.parse_args()
    month, data = download()
    out, ranges, countries = build(data)
    OUT.write_bytes(out)
    print(f"{OUT.relative_to(ROOT)}: {month}, {ranges} ranges, {countries} codes, {len(out) // 1024} KB")


if __name__ == "__main__":
    main()
