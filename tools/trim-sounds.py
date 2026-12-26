#!/usr/bin/env python3
"""Makes sounds/orchestra.sf3, the sounds Fullscore comes with, out of MuseScore_General_Full.sf3.

    pip install numpy soundfile
    tools/trim-sounds.py MuseScore_General_Full.sf3 sounds/orchestra.sf3

The full font is in Debian's and Ubuntu's `musescore-general-soundfont` package. The result is an
ordinary SF3 file with the original bank and program numbers, so the full font can take its place.
It is smaller because it has only orchestral sounds, one channel of each stereo pair, no parts of
samples that never play, no notes far outside an instrument's range, and stronger compression.
"""
import io
import struct
import sys
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import soundfile

START, START_COARSE, PAN, INSTRUMENT, KEYS, ATTENUATION, SAMPLE, MODE = 0, 4, 17, 41, 43, 48, 53, 54
END, LOOP_START, LOOP_END = 1, 2, 3
RIGHT = 2
ANY = (0, 127)

# (bank, program): lowest and highest key to keep samples for.
WANTED = {
    (17, 72): ANY, (17, 73): ANY, (17, 68): ANY, (17, 69): ANY, (17, 71): ANY, (17, 65): ANY,
    (17, 66): ANY, (17, 70): ANY, (17, 60): ANY, (17, 56): ANY, (17, 57): ANY, (17, 58): ANY,
    (17, 59): ANY, (17, 52): ANY, (17, 40): ANY, (17, 41): ANY, (17, 42): ANY, (17, 43): ANY,
    (0, 47): ANY, (0, 9): ANY, (0, 13): ANY, (0, 11): ANY, (0, 12): ANY, (0, 46): ANY, (0, 8): ANY,
    (0, 0): (21, 108),
    # Bands, choirs and smaller groups.
    (17, 64): ANY, (17, 67): ANY, (17, 74): ANY, (17, 19): ANY, (17, 21): ANY, (0, 14): ANY, (0, 4): ANY, (0, 6): ANY,
    (0, 24): ANY, (0, 26): ANY, (0, 27): ANY, (0, 32): ANY, (0, 33): ANY,
}
for bank, keys in {20: (55, 100), 25: (55, 96), 30: (48, 88), 40: (36, 79), 50: (23, 64)}.items():
    WANTED |= {(bank + 1, 48): keys, (bank + 1, 44): keys, (bank, 45): keys}

# Unpitched percussion: for each kit, the keys to keep. The orchestra's kit has kettledrums from 41 to
# 53, where the standard one has tom-toms and cymbals.
DRUMS = 128
KITS = {48: {*range(35, 41), *range(54, 88)}, 0: {*range(35, 88)}}

# Compression for each group of sounds, 0 (best) to 1.
QUALITY = {"drums": 0.6, "wind": 0.6, "strings": 1.0, "piano": 0.9}


def read(path):
    data = open(path, "rb").read()
    found = {}

    def walk(at, end):
        while at + 8 <= end:
            name, size = data[at:at + 4], struct.unpack("<I", data[at + 4:at + 8])[0]
            if name in (b"LIST", b"RIFF"):
                walk(at + 12, at + 8 + size)
            else:
                found[name.decode()] = data[at + 8:at + 8 + size]
            at += 8 + size + (size & 1)

    walk(0, len(data))
    return found


def rows(chunk, form):
    return [list(r) for r in struct.iter_unpack(form, chunk)]


def zones(bags, gens, mods, first, last):
    out = []
    for (g0, m0), (g1, m1) in zip(bags[first:last], bags[first + 1:last + 1]):
        out.append(([tuple(g) for g in gens[g0:g1]], [tuple(m) for m in mods[m0:m1]]))
    return out


def get(zone, gen, default=None):
    return next((v for g, v in zone[0] if g == gen), default)


def put(zone, gen, value):
    """Sets a generator. Key ranges have to come first and the sample last."""
    rest = [x for x in zone[0] if x[0] != gen]
    zone[0][:] = [(gen, value & 0xFFFF)] + rest if gen == KEYS else rest[:-1] + [(gen, value & 0xFFFF)] + rest[-1:]


def signed(v):
    return v - 0x10000 if v & 0x8000 else v


def keys_of(zone):
    v = get(zone, KEYS, 127 << 8)
    return v & 0xFF, v >> 8


def stretch(found, low, high):
    """Drops zones outside a range, and lets those at the edges cover everything beyond."""
    kept = [z for z in found if keys_of(z)[1] >= low and keys_of(z)[0] <= high]
    for z in kept:
        a, b = keys_of(z)
        put(z, KEYS, (0 if a <= low else a) | (127 if b >= high else b) << 8)
    return kept


def main(source, target):
    c = read(source)
    presets, pbag = rows(c["phdr"], "<20sHHHIII"), rows(c["pbag"], "<HH")
    instruments, ibag = rows(c["inst"], "<20sH"), rows(c["ibag"], "<HH")
    pgen, igen = rows(c["pgen"], "<HH"), rows(c["igen"], "<HH")
    pmod, imod = rows(c["pmod"], "<HHhHH"), rows(c["imod"], "<HHhHH")
    heads = rows(c["shdr"], "<20sIIIIIBbHH")

    new_presets, new_instruments, made, used = [], [], {}, {}
    for i, p in enumerate(presets[:-1]):
        low_high = WANTED.get((p[2], p[1]))
        keys = frozenset(KITS.get(p[1], ())) if p[2] == DRUMS else None
        if keys:
            low_high = ANY
        if low_high is None:
            continue
        group = "drums" if keys else "piano" if p[1] == 0 else "strings" if p[2] >= 20 else "wind"
        found = zones(pbag, pgen, pmod, p[3], presets[i + 1][3])
        common = [z for z in found[:1] if get(z, INSTRUMENT) is None]
        # The highest layers are the same samples again, sped up.
        inner = [z for z in found[len(common):] if keys_of(z)[0] < 96]
        kept = []
        for z in inner:
            low, high = keys_of(z)
            if high >= 79 and get(z, KEYS) is not None:
                put(z, KEYS, low | 127 << 8)
            old = get(z, INSTRUMENT)
            parts = zones(ibag, igen, imod, instruments[old][1], instruments[old + 1][1])
            if keys:
                parts = parts[:1] * (get(parts[0], SAMPLE) is None) + [x for x in parts if get(x, SAMPLE) is not None and keys_of(x)[0] in keys]
                if all(get(x, SAMPLE) is None for x in parts):
                    continue
            if (old, low_high, keys) not in made:
                made[old, low_high, keys] = len(new_instruments)
                new_instruments.append((instruments[old][0], instrument(
                    parts, heads, low_high, group, used)))
            put_last(z, INSTRUMENT, made[old, low_high, keys])
            kept.append(z)
        new_presets.append((p, common + kept))

    order = sorted(used)
    number = {old: new for new, old in enumerate(order)}

    def squeeze(old):
        info, h = used[old], heads[old]
        waves, rate = soundfile.read(io.BytesIO(c["smpl"][h[1]:h[2]]), dtype="float32")
        cut = min(info["starts"])
        end = min(len(waves), h[4] + 32) if info["loops"] else len(waves)
        if not info["loops"]:
            # A struck or plucked note is over once it is 66 dB down.
            loud = np.maximum.accumulate(np.abs(waves[::-1]))[::-1]
            end = min(end, int(np.searchsorted(-loud, -loud.max() / 2000)) + 1000)
        waves = waves[cut:end]
        if not info["loops"]:
            waves[-1000:] *= np.linspace(1, 0, len(waves[-1000:]))
        out = io.BytesIO()
        soundfile.write(out, waves, rate, format="OGG", subtype="VORBIS", compression_level=QUALITY[info["group"]])
        return cut, out.getvalue()

    with ThreadPoolExecutor() as pool:
        packed = list(pool.map(squeeze, order))
    cuts = {old: cut for old, (cut, _) in zip(order, packed)}

    blob, shdr, sizes = b"", b"", {}
    for old, (cut, data) in zip(order, packed):
        h = heads[old]
        shdr += struct.pack("<20sIIIIIBbHH", h[0], len(blob), len(blob) + len(data), max(h[3] - cut, 0), max(h[4] - cut, 0),
                            h[5], h[6], h[7], 0, 0x11)
        blob += data
        group = used[old]["group"]
        sizes[group] = sizes.get(group, 0) + len(data)
    shdr += struct.pack("<20sIIIIIBbHH", b"EOS", *[0] * 9)

    for _, found in new_instruments:
        whole = found[0] if get(found[0], SAMPLE) is None else ([], [])
        for z in found:
            old = get(z, SAMPLE)
            if old is None:
                continue
            start = offset(z, whole) - cuts[old]
            put(z, START, start & 0x7FFF)
            put(z, START_COARSE, start >> 15)
            put_last(z, SAMPLE, number[old])

    def table(items, head):
        """Headers, bags, generators and modulators of presets or instruments."""
        h = bag = gen = mod = b""
        bags = 0
        for item, found in items:
            h += head(item, bags)
            for g, m in found:
                bag += struct.pack("<HH", len(gen) // 4, len(mod) // 10)
                gen += b"".join(struct.pack("<HH", *x) for x in g)
                mod += b"".join(struct.pack("<HHhHH", *x) for x in m)
                bags += 1
        bag += struct.pack("<HH", len(gen) // 4, len(mod) // 10)
        return h, bag, mod + bytes(10), gen + bytes(4), bags

    ph, pb, pm, pg, n = table(new_presets, lambda p, at: struct.pack("<20sHHHIII", p[0], p[1], p[2], at, *p[4:]))
    ph += struct.pack("<20sHHHIII", b"EOP", 0, 0, n, 0, 0, 0)
    ih, ib, im, ig, n = table(new_instruments, lambda name, at: struct.pack("<20sH", name, at))
    ih += struct.pack("<20sH", b"EOI", n)

    def chunk(name, body):
        return name + struct.pack("<I", len(body)) + body + bytes(len(body) & 1)

    def text(s):
        s = s.encode() + b"\0"
        return s + bytes(len(s) & 1)

    info = chunk(b"ifil", struct.pack("<HH", 3, 1)) + chunk(b"isng", text("EMU8000")) + chunk(b"INAM", text("Fullscore Orchestra"))
    info += chunk(b"ICOP", c["ICOP"]) + chunk(b"ICMT", text("Trimmed from MuseScore_General_Full by tools/trim-sounds.py. See sounds/LICENSE."))
    tables = [(b"phdr", ph), (b"pbag", pb), (b"pmod", pm), (b"pgen", pg), (b"inst", ih), (b"ibag", ib), (b"imod", im), (b"igen", ig), (b"shdr", shdr)]
    body = b"sfbk" + chunk(b"LIST", b"INFO" + info) + chunk(b"LIST", b"sdta" + chunk(b"smpl", blob))
    body += chunk(b"LIST", b"pdta" + b"".join(chunk(*t) for t in tables))
    open(target, "wb").write(chunk(b"RIFF", body))
    print(f"{len(new_presets)} sounds, {len(order)} samples, {len(body) / 1e6:.1f} MB:", {k: f"{v / 1e6:.1f}" for k, v in sizes.items()})


def put_last(zone, gen, value):
    zone[0][:] = [x for x in zone[0] if x[0] != gen] + [(gen, value)]


def offset(zone, common):
    def read_(gen):
        return signed(get(zone, gen, get(common, gen, 0)))
    return read_(START) + read_(START_COARSE) * 32768


def instrument(found, heads, low_high, group, used):
    common = found[:1] if get(found[0], SAMPLE) is None else []
    shared = common[0] if common else ([], [])
    inner = [z for z in found[len(common):] if get(z, SAMPLE) is not None]
    stereo = any(heads[get(z, SAMPLE)][9] & RIGHT for z in inner)
    if stereo:
        inner = [z for z in inner if not heads[get(z, SAMPLE)][9] & RIGHT]
        for z in inner:
            # Both sides together were 3 dB louder. Players of the format take 0.4 of what is asked.
            put(z, ATTENUATION, signed(get(z, ATTENUATION, get(shared, ATTENUATION, 0))) - 75)
        for z in common + inner:
            z[0][:] = [x for x in z[0] if x[0] != PAN]
    if low_high != ANY:
        inner = stretch(inner, *low_high)
    if group == "piano":
        inner = every_other(inner)
    for z in inner:
        s = used.setdefault(get(z, SAMPLE), {"starts": [], "loops": False, "group": group})
        s["starts"].append(offset(z, shared))
        s["loops"] |= bool(get(z, MODE, get(shared, MODE, 0)) & 1)
    return common + inner


def every_other(inner):
    """Keeps half the samples, each covering its neighbour's keys as well."""
    inner = sorted(inner, key=keys_of)
    out = []
    for i in range(0, len(inner), 2):
        if i + 1 < len(inner):
            put(inner[i], KEYS, keys_of(inner[i])[0] | keys_of(inner[i + 1])[1] << 8)
        out.append(inner[i])
    return out


if __name__ == "__main__":
    main(*sys.argv[1:])
