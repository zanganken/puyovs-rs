"""Anonymise a .rvs v3 replay: player names -> P1..Pn, clock time -> 00:00:00,
padding and uninitialised bytes -> 0, blobs re-compressed. Game data is untouched.
usage: anonymise_rvs.py NAMES_FILE SRC DST
NAMES_FILE lists every player name in the corpus, one per line. The script refuses to
write a file whose game data still contains one of them."""
import sys, struct, zlib
KEY = b'pvs2424'
def xor(b): return bytes(c ^ KEY[i % 7] for i, c in enumerate(b))
names_file, src, dst = sys.argv[1:4]
names = [n.encode('latin1') for n in open(names_file, encoding='latin1').read().split('\n') if len(n) >= 3]
d = open(src, 'rb').read()
assert d[:4] == b'RPVS' and struct.unpack_from('<h', d, 4)[0] == 3
hdr = bytearray(d[:116])
hdr[17:26] = b'00:00:00\0'
hdr[26:28] = b'\0\0'; hdr[33:36] = b'\0\0\0'
hdr[76:116] = bytes(40)  # futureRules
n = struct.unpack_from('<i', d, 68)[0]
out = bytearray(hdr); off = 116; changed = {'mvpad': 0, 'msgtail': 0}
for i in range(n):
    h = bytearray(d[off:off + 64]); sm, smsg, cm, cmsg = struct.unpack_from('<4I', h, 48); off += 64
    mv = zlib.decompress(xor(d[off:off + cm])) if cm else b''; off += cm
    ms = zlib.decompress(xor(d[off:off + cmsg])) if cmsg else b''; off += cmsg
    assert len(mv) == sm and len(ms) == smsg
    mv = bytearray(mv)
    for j in range(0, len(mv), 8):
        if mv[j + 5:j + 8] != b'\0\0\0': changed['mvpad'] += 1
        mv[j + 5:j + 8] = b'\0\0\0'
    ms = bytearray(ms)
    for j in range(0, len(ms), 68):
        body = ms[j + 4:j + 68]; k = body.find(b'\0'); k = 64 if k < 0 else k
        if any(body[k:]): changed['msgtail'] += 1
        ms[j + 4 + k:j + 68] = bytes(64 - k)
    had_name = h[0] != 0
    h[0:32] = (f'P{i + 1}'.encode() if had_name else b'').ljust(32, b'\0')
    h[34:36] = b'\0\0'; h[45:48] = b'\0\0\0'
    cmv = xor(zlib.compress(bytes(mv))) if mv else b''
    cms = xor(zlib.compress(bytes(ms))) if ms else b''
    struct.pack_into('<4I', h, 48, len(mv), len(ms), len(cmv), len(cms))
    out += h + cmv + cms
    for blob in (mv, ms):
        for nm in names:
            assert nm.lower() not in bytes(blob).lower(), f'name {nm!r} found in blob of player {i + 1}'
assert off == len(d), 'trailing bytes'
for nm in names: assert nm.lower() not in bytes(out[:116]).lower()
open(dst, 'wb').write(out)
print(dst, len(d), '->', len(out), changed)
