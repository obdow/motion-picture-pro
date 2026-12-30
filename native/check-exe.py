"""Looks for a linker mistake that crashes the program on Windows but not in Wine.   python3 check-exe.py program.exe

A 64-bit program only holds 64-bit addresses. A list entry that tells Windows to move a 32-bit number means that the
linker took an offset (for example of thread storage) for an address. Windows then changes it, and the program crashes."""
import struct
import sys

d = open(sys.argv[1], "rb").read()
pe = struct.unpack_from("<I", d, 60)[0]
count, opt = struct.unpack_from("<H", d, pe + 6)[0], struct.unpack_from("<H", d, pe + 20)[0]
rva, size = struct.unpack_from("<II", d, pe + 24 + 112 + 5 * 8)
sections = [struct.unpack_from("<IIII", d, pe + 24 + opt + i * 40 + 8) for i in range(count)]
pos = next((raw + rva - va for vsize, va, rsize, raw in sections if va <= rva < va + max(vsize, rsize)), None)
if not size or pos is None:
    sys.exit("The program has no list of addresses to move")
end, good, bad = pos + size, 0, []
while pos < end:
    page, length = struct.unpack_from("<II", d, pos)
    if not length:
        break
    for q in range(pos + 8, pos + length, 2):
        e = struct.unpack_from("<H", d, q)[0]
        if e >> 12 == 10:
            good += 1
        elif e >> 12:
            bad.append(hex(page + (e & 4095)))
    pos += length
if bad or not good:
    sys.exit(f"This program would crash on Windows: {len(bad)} offsets are marked as movable, for example {bad[:5]}")
print(f"The program can be moved in memory: {good} addresses, no offsets among them")
