#!/usr/bin/env python3
"""Build assets/outlines.bin from Natural Earth 1:50m GeoJSON (public domain).

    python3 -I tools/make_outlines.py STATES.geojson COUNTRIES.geojson assets/outlines.bin

STATES is ne_50m_admin_1_states_provinces.geojson and COUNTRIES is
ne_50m_admin_0_countries.geojson, from github.com/nvkelso/natural-earth-vector.

The file is a list of rings. Each ring is a little-endian u16 count, then
that many points as i16 latitude and i16 longitude in hundredths of a degree.
It holds the US states, the Canadian provinces, the outline of Mexico, and
the British Isles with the coasts that face them.
"""
import json
import struct
import sys

states_path, countries_path, out_path = sys.argv[1:4]


def rings_of(geometry):
    polys = geometry["coordinates"]
    if geometry["type"] == "Polygon":
        polys = [polys]
    for poly in polys:
        for ring in poly:
            yield ring


WHOLE_COUNTRIES = (
    "Mexico",
    "United Kingdom",
    "Ireland",
    "Isle of Man",
    "Jersey",
    "Guernsey",
    "France",
    "Belgium",
    "Netherlands",
)

rings = []
states = json.load(open(states_path))
for feature in states["features"]:
    if feature["properties"].get("admin") in ("United States of America", "Canada"):
        rings.extend(rings_of(feature["geometry"]))
countries = json.load(open(countries_path))
for feature in countries["features"]:
    name = feature["properties"].get("ADMIN") or feature["properties"].get("admin")
    if name in WHOLE_COUNTRIES:
        rings.extend(rings_of(feature["geometry"]))

out = bytearray()
points = 0
for ring in rings:
    quantised = []
    for lon, lat in ring:
        point = (round(lat * 100), round(lon * 100))
        if not quantised or quantised[-1] != point:
            quantised.append(point)
    if len(quantised) < 2:
        continue
    for start in range(0, len(quantised), 60000):
        part = quantised[start:start + 60001]
        out += struct.pack("<H", len(part))
        for lat, lon in part:
            out += struct.pack("<hh", lat, lon)
        points += len(part)
open(out_path, "wb").write(out)
print(f"{len(rings)} rings, {points} points, {len(out)} bytes")
