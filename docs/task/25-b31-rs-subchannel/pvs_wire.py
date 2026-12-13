#!/usr/bin/env python3
"""Throwaway PVS_ENet harness (u32 fields are big-endian, as PVS_Packet uses htonl) for the issue-23 and issue-25 live tests.

Talks the Legacy PuyoVS wire protocol (ENet 1.3.6, 10 channels, all traffic
reliable on channel 0, PVS_ENet packet layout from puyonexus/puyovs
PVS_ENet/PVS_Client.cpp) through ctypes over a libenet.so built from the
upstream ThirdParty/enet sources.

Modes:
  proxy   ENet proxy: listens on :2424, opens one upstream connection per
          client, forwards every packet unchanged, except that for clients
          whose login name is in --inject it appends '|rs:1' to outgoing
          game-channel (subchannel 3) 'update|' messages. Logs all decoded
          traffic.
          Issue 25: for clients whose login name is in --advertise, the proxy
          plays the Rust Client's side of ADR 0007. It tracks each client's
          channels from the server's replies and injects a Rust Advertisement
          (PT_MESCHANNELPEER, subchannel --adv-sub, text --adv-msg) as if the
          client sent it: to every other peer in a join reply, and to each
          peer that joins later. Commands on stdin:
            adv <name> [chan-substring]  re-send to every peer in that
                                         client's channels (mid-Match etc.)
            who                          print tracked channels and statuses
            note <text>                  write a marker line in the log
          Received subchannel-82 messages are tagged RS-RECV; anything a
          client itself sends on subchannel 82 is tagged SUB82-FROM-CLIENT.
  ranked  Two scripted clients log in (registering if needed) and each send
          'new|<ver>|0' on the match subchannel; logs what the server sends.
"""
import argparse
import ctypes as C
import hashlib
import os
import select
import struct
import sys
import time

# ---------------------------------------------------------------- ENet ----

class ENetAddress(C.Structure):
    _fields_ = [("host", C.c_uint32), ("port", C.c_uint16)]


class ENetPacket(C.Structure):
    _fields_ = [
        ("referenceCount", C.c_size_t),
        ("flags", C.c_uint32),
        ("data", C.POINTER(C.c_uint8)),
        ("dataLength", C.c_size_t),
        ("freeCallback", C.c_void_p),
        ("userData", C.c_void_p),
    ]


class ENetEvent(C.Structure):
    _fields_ = [
        ("type", C.c_int),
        ("peer", C.c_void_p),
        ("channelID", C.c_uint8),
        ("data", C.c_uint32),
        ("packet", C.POINTER(ENetPacket)),
    ]


EV_NONE, EV_CONNECT, EV_DISCONNECT, EV_RECEIVE = 0, 1, 2, 3
RELIABLE = 1
N_CHANNELS = 10

enet = None


def load_enet(path):
    global enet
    enet = C.CDLL(path)
    enet.enet_initialize.restype = C.c_int
    enet.enet_host_create.restype = C.c_void_p
    enet.enet_host_create.argtypes = [C.POINTER(ENetAddress), C.c_size_t, C.c_size_t, C.c_uint32, C.c_uint32]
    enet.enet_host_connect.restype = C.c_void_p
    enet.enet_host_connect.argtypes = [C.c_void_p, C.POINTER(ENetAddress), C.c_size_t, C.c_uint32]
    enet.enet_host_service.restype = C.c_int
    enet.enet_host_service.argtypes = [C.c_void_p, C.POINTER(ENetEvent), C.c_uint32]
    enet.enet_host_flush.argtypes = [C.c_void_p]
    enet.enet_address_set_host.restype = C.c_int
    enet.enet_address_set_host.argtypes = [C.POINTER(ENetAddress), C.c_char_p]
    enet.enet_packet_create.restype = C.POINTER(ENetPacket)
    enet.enet_packet_create.argtypes = [C.c_char_p, C.c_size_t, C.c_uint32]
    enet.enet_packet_destroy.argtypes = [C.POINTER(ENetPacket)]
    enet.enet_peer_send.restype = C.c_int
    enet.enet_peer_send.argtypes = [C.c_void_p, C.c_uint8, C.POINTER(ENetPacket)]
    enet.enet_peer_disconnect.argtypes = [C.c_void_p, C.c_uint32]
    enet.enet_host_destroy.argtypes = [C.c_void_p]
    assert enet.enet_initialize() == 0


def addr(host, port):
    a = ENetAddress()
    if host in ("", "0.0.0.0"):
        a.host = 0
    else:
        assert enet.enet_address_set_host(C.byref(a), host.encode()) == 0, host
    a.port = port
    return a


def packet_bytes(ev):
    p = ev.packet.contents
    return C.string_at(p.data, p.dataLength)


def send(host, peer, data):
    pkt = enet.enet_packet_create(data, len(data), RELIABLE)
    enet.enet_peer_send(peer, 0, pkt)
    enet.enet_host_flush(host)


# ----------------------------------------------------------- PVS_ENet ----

PT = {1: "CONNECT", 2: "MESSERVER", 3: "MESCHANNEL", 4: "MESCHANNELPEER",
      5: "RAWMESCHANNEL", 6: "RAWMESCHANNELPEER", 7: "NAME",
      8: "REQUESTNEWCHANNEL", 9: "REQUESTJOINCHANNEL", 10: "REQUESTLEAVECHANNEL",
      11: "PEERJOINCHANNEL", 12: "PEERLIST", 13: "CHANNELLIST", 14: "NEWCHANNEL",
      15: "CHANGEDESCRIPTION", 16: "CHANGESTATUS"}
SUB_GAME = 3
SRV_USERINFO, SRV_LOGIN, SRV_REGISTER, SRV_MATCH, SRV_INFO = 1, 2, 3, 9, 11


class Reader:
    def __init__(self, b):
        self.b, self.i = b, 0

    def u8(self):
        v = self.b[self.i]; self.i += 1; return v

    def u32(self):
        v = struct.unpack_from(">I", self.b, self.i)[0]; self.i += 4; return v

    def s(self):
        j = self.b.index(b"\0", self.i)
        v = self.b[self.i:j].decode("utf-8", "replace"); self.i = j + 1; return v

    def rest(self):
        return self.b[self.i:]


def cstr(s):
    return s.encode("utf-8") + b"\0"


def c2s_messerver(my_id, sub, msg):
    return struct.pack(">BIB", 2, my_id, sub) + cstr(msg)


def c2s_name(my_id, name):
    return struct.pack(">BI", 7, my_id) + cstr(name)


def decode(b, upstream):
    """Human-readable one-liner. upstream=True means client->server layout."""
    try:
        r = Reader(b)
        t = r.u8()
        n = PT.get(t, f"?{t}")
        if t == 1 and not upstream:
            return f"CONNECT id={r.u32()}"
        if t == 2:
            if upstream:
                return f"MESSERVER id={r.u32()} sub={r.u8()} {r.s()!r}"
            return f"MESSERVER sub={r.u8()} {r.s()!r}"
        if t == 3:
            return f"MESCHANNEL id={r.u32()} sub={r.u8()} ch={r.s()!r} {r.s()!r}"
        if t == 4:
            if upstream:
                return f"MESCHANNELPEER id={r.u32()} sub={r.u8()} to={r.u32()} ch={r.s()!r} {r.s()!r}"
            return f"MESCHANNELPEER from={r.u32()} sub={r.u8()} ch={r.s()!r} {r.s()!r}"
        if t == 7:
            if upstream:
                return f"NAME id={r.u32()} {r.s()!r}"
            ok = r.u8()
            return f"NAME ok={ok}" + (f" {r.s()!r} old={r.s()!r}" if ok else "")
        return f"{n} {r.rest()[:200]!r}"
    except Exception as e:  # noqa: BLE001 - logging only
        return f"undecodable ({e}) {b[:200]!r}"


def inject_rs(b, tag):
    """Append |<tag> to a client->server game-channel 'update|' message."""
    r = Reader(b)
    t = r.u8()
    if t not in (3, 4):
        return None
    my_id, sub = r.u32(), r.u8()
    if sub != SUB_GAME:
        return None
    target = r.u32() if t == 4 else None
    ch, msg = r.s(), r.s()
    if not msg.startswith("update|"):
        return None
    msg = msg + "|" + tag
    head = struct.pack(">BIB", t, my_id, sub) + (struct.pack(">I", target) if t == 4 else b"")
    return head + cstr(ch) + cstr(msg)


def c2s_peer_msg(my_id, sub, to, ch, msg):
    return struct.pack(">BIBI", 4, my_id, sub, to) + cstr(ch) + cstr(msg)


def track_downstream(c, b):
    """Update c['id'] / c['chans'] from a server->client packet.

    Returns a list of (channel, peer_id) the client should now advertise to:
    every other peer of a join reply, or the peer that just joined."""
    r = Reader(b)
    t = r.u8()
    new = []
    if t == 1:
        c["id"] = r.u32()
    elif t == 9:  # join reply: ok, ch, desc, n, (id, name, status)*n
        if r.u8():
            ch, _desc, n = r.s(), r.s(), r.u32()
            peers = {}
            for _ in range(n):
                pid, name, st = r.u32(), r.s(), r.u8()
                peers[pid] = [name, st]
            c["chans"][ch] = peers
            new = [(ch, pid) for pid in peers if pid != c["id"]]
    elif t == 11:  # peer join/leave: join, ch, id, name, [status]
        join, ch, pid, name = r.u8(), r.s(), r.u32(), r.s()
        st = r.u8() if r.i < len(r.b) else None
        peers = c["chans"].setdefault(ch, {})
        if join:
            peers[pid] = [name, st]
            if pid != c["id"]:
                new = [(ch, pid)]
        else:
            peers.pop(pid, None)
    elif t == 16:  # status: id, ch, new, old
        pid, ch, st = r.u32(), r.s(), r.u8()
        if pid in c["chans"].get(ch, {}):
            c["chans"][ch][pid][1] = st
    return new


def track_upstream(c, b):
    r = Reader(b)
    if r.u8() == 10:  # client leaves a channel
        r.u32()
        c["chans"].pop(r.s(), None)


def login_name(b):
    r = Reader(b)
    if r.u8() != 2:
        return None
    r.u32()
    if r.u8() not in (SRV_LOGIN, SRV_REGISTER):
        return None
    return r.s().split("|", 1)[0]


# --------------------------------------------------------------- logging --

LOG = None
T0 = time.time()


def log(line):
    s = f"[{time.time() - T0:8.3f}] {line}"
    print(s, flush=True)
    if LOG:
        LOG.write(s + "\n"); LOG.flush()


# ----------------------------------------------------------------- proxy --

def run_proxy(a):
    listen = enet.enet_host_create(C.byref(addr(a.listen, 2424)), 32, N_CHANNELS, 0, 0)
    assert listen, "cannot listen on 2424"
    log(f"proxy listening on {a.listen or '0.0.0.0'}:2424 -> {a.upstream}:{a.upstream_port}; inject={a.inject} tag={a.tag}"
        f" advertise={a.advertise} adv-sub={a.adv_sub} adv-msg={a.adv_msg!r}")
    conns = {}  # downstream peer -> dict(host, up_peer, ready, queue, name, id, chans)
    ev = ENetEvent()

    def status_of(c, ch, pid):
        e = c["chans"].get(ch, {}).get(pid)
        return "?" if e is None else (f"{e[0]}/st{e[1]}")

    def advertise(c, ch, pid, why):
        b = c2s_peer_msg(c["id"], a.adv_sub, pid, ch, a.adv_msg)
        log(f"c{c['n']}({c['name']}) >> ADV[{why}] from {status_of(c, ch, c['id'])} to {status_of(c, ch, pid)}"
            f" ch={ch!r}: {decode(b, True)}")
        send(c["host"], c["up"], b)

    def command(line):
        w = line.split()
        if not w:
            return
        if w[0] == "note":
            log("NOTE " + line[4:].strip())
        elif w[0] == "who":
            for c in conns.values():
                log(f"WHO c{c['n']}({c['name']}) id={c['id']} chans={c['chans']}")
        elif w[0] == "adv" and len(w) >= 2:
            cs = [c for c in conns.values() if c["name"] == w[1]]
            if not cs:
                log(f"adv: no client named {w[1]!r}")
            for c in cs:
                for ch, peers in c["chans"].items():
                    if len(w) > 2 and w[2] not in ch:
                        continue
                    for pid in peers:
                        if pid != c["id"]:
                            advertise(c, ch, pid, "manual")
        else:
            log(f"unknown command {line!r}")

    inbuf = b""
    while True:
        if select.select([sys.stdin], [], [], 0)[0]:
            inbuf += os.read(sys.stdin.fileno(), 4096)
            while b"\n" in inbuf:
                line, inbuf = inbuf.split(b"\n", 1)
                command(line.decode().strip())
        while enet.enet_host_service(listen, C.byref(ev), 5) > 0:
            p = ev.peer
            if ev.type == EV_CONNECT:
                h = enet.enet_host_create(None, 1, N_CHANNELS, 0, 0)
                up = enet.enet_host_connect(h, C.byref(addr(a.upstream, a.upstream_port)), N_CHANNELS, 0)
                conns[p] = dict(host=h, up=up, ready=False, queue=[], name=None, n=len(conns) + 1, id=None, chans={})
                log(f"c{conns[p]['n']} downstream connected")
            elif ev.type == EV_RECEIVE:
                c = conns[p]
                b = packet_bytes(ev)
                enet.enet_packet_destroy(ev.packet)
                nm = login_name(b)
                if nm:
                    c["name"] = nm
                track_upstream(c, b)
                tag = f"c{c['n']}({c['name']})"
                if b[0] in (3, 4) and len(b) > 5 and b[5] == a.adv_sub:
                    tag += " SUB82-FROM-CLIENT"
                if c["name"] in a.inject:
                    nb = inject_rs(b, a.tag)
                    if nb is not None:
                        log(f"{tag} >> INJECT {decode(b, True)}  ==>  {decode(nb, True)}")
                        b = nb
                    else:
                        log(f"{tag} >> {decode(b, True)}")
                else:
                    log(f"{tag} >> {decode(b, True)}")
                if c["ready"]:
                    send(c["host"], c["up"], b)
                else:
                    c["queue"].append(b)
            elif ev.type == EV_DISCONNECT:
                c = conns.pop(p, None)
                if c:
                    log(f"c{c['n']}({c['name']}) downstream disconnected")
                    enet.enet_peer_disconnect(c["up"], 0)
                    enet.enet_host_flush(c["host"])
        for p, c in list(conns.items()):
            while enet.enet_host_service(c["host"], C.byref(ev), 0) > 0:
                tag = f"c{c['n']}({c['name']})"
                if ev.type == EV_CONNECT:
                    c["ready"] = True
                    log(f"{tag} upstream connected")
                    for b in c["queue"]:
                        send(c["host"], c["up"], b)
                    c["queue"].clear()
                elif ev.type == EV_RECEIVE:
                    b = packet_bytes(ev)
                    enet.enet_packet_destroy(ev.packet)
                    mark = " RS-RECV" if b[0] == 4 and len(b) > 5 and b[5] == a.adv_sub else ""
                    log(f"{tag} <<{mark} {decode(b, False)}")
                    send(listen, p, b)
                    try:
                        todo = track_downstream(c, b)
                    except Exception as e:  # noqa: BLE001 - logging only
                        log(f"{tag} track error {e}")
                        todo = []
                    if c["name"] in a.advertise:
                        for ch, pid in todo:
                            advertise(c, ch, pid, "join-reply" if b[0] == 9 else "peer-joined")
                elif ev.type == EV_DISCONNECT:
                    log(f"{tag} upstream disconnected")
                    enet.enet_peer_disconnect(p, 0)


# ---------------------------------------------------------------- client --

class Bot:
    def __init__(self, label, server, port):
        self.label = label
        self.host = enet.enet_host_create(None, 1, N_CHANNELS, 0, 0)
        self.peer = enet.enet_host_connect(self.host, C.byref(addr(server, port)), N_CHANNELS, 0)
        self.id = None
        self.inbox = []

    def pump(self, ms=0):
        ev = ENetEvent()
        while enet.enet_host_service(self.host, C.byref(ev), ms) > 0:
            ms = 0
            if ev.type == EV_RECEIVE:
                b = packet_bytes(ev)
                enet.enet_packet_destroy(ev.packet)
                log(f"{self.label} << {decode(b, False)}")
                r = Reader(b)
                t = r.u8()
                if t == 1:
                    self.id = r.u32()
                self.inbox.append(b)
            elif ev.type == EV_CONNECT:
                log(f"{self.label} connected")
            elif ev.type == EV_DISCONNECT:
                log(f"{self.label} disconnected")

    def send(self, b):
        log(f"{self.label} >> {decode(b, True)}")
        send(self.host, self.peer, b)

    def server_msg(self, sub, msg):
        self.send(c2s_messerver(self.id, sub, msg))

    def wait_srv(self, sub, secs=10):
        end = time.time() + secs
        while time.time() < end:
            for i, b in enumerate(self.inbox):
                if b[0] == 2 and b[1] == sub:
                    del self.inbox[i]
                    return Reader(b[2:]).s()
            self.pump(20)
        return None

    def login(self, name, password):
        end = time.time() + 10
        while self.id is None and time.time() < end:
            self.pump(20)
        assert self.id is not None, f"{self.label}: no CONNECT"
        md5 = hashlib.md5(password.encode()).hexdigest()
        self.server_msg(SRV_LOGIN, f"{name}|{md5}")
        r = self.wait_srv(SRV_LOGIN)
        if r == "namefail":
            self.server_msg(SRV_REGISTER, f"{name}|{md5}")
            assert self.wait_srv(SRV_REGISTER) == "ok", f"{self.label}: register failed"
            self.server_msg(SRV_LOGIN, f"{name}|{md5}")
            r = self.wait_srv(SRV_LOGIN)
        assert r and r.startswith("ok"), f"{self.label}: login {r!r}"
        self.send(c2s_name(self.id, name))
        end = time.time() + 5
        while time.time() < end:
            self.pump(20)
            if any(b[0] == 7 for b in self.inbox):
                break

    def close(self):
        enet.enet_peer_disconnect(self.peer, 0)
        end = time.time() + 2
        while time.time() < end:
            self.pump(20)


def run_ranked(a):
    vers = a.versions
    bots = []
    for i, v in enumerate(vers):
        b = Bot(f"bot{i + 1}(v{v})", a.upstream, a.upstream_port)
        b.login(f"{a.prefix}{i + 1}", "t23-test")
        b.server_msg(SRV_INFO, f"getrankedcount|{v}")
        b.wait_srv(SRV_INFO, 3)
        bots.append(b)
    for b, v in zip(bots, vers):
        b.server_msg(SRV_MATCH, f"new|{v}|{a.rule}")
        for _ in range(10):
            b.pump(20)
    end = time.time() + a.wait
    nxt = time.time() + a.find_every
    while time.time() < end:
        for b in bots:
            b.pump(10)
        if a.find_every and time.time() > nxt:
            for b in bots:
                b.server_msg(SRV_MATCH, f"find|{a.rule}")
            nxt = time.time() + a.find_every
    for b, v in zip(bots, vers):
        b.server_msg(SRV_INFO, f"getrankedcount|{v}")
        b.wait_srv(SRV_INFO, 3)
    for b in bots:
        b.server_msg(SRV_MATCH, "quit")
        b.pump(200)
    for b in bots:
        b.close()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["proxy", "ranked"])
    ap.add_argument("--lib", default="/tmp/enetbuild/libenet.so")
    ap.add_argument("--upstream", default="127.0.0.1")
    ap.add_argument("--upstream-port", type=int, default=2425)
    ap.add_argument("--listen", default="")
    ap.add_argument("--inject", nargs="*", default=[])
    ap.add_argument("--tag", default="rs:1")
    ap.add_argument("--advertise", nargs="*", default=[])
    ap.add_argument("--adv-sub", type=int, default=82)
    ap.add_argument("--adv-msg", default="rs|1")
    ap.add_argument("--versions", nargs="*", default=["31", "32"])
    ap.add_argument("--rule", default="0")
    ap.add_argument("--prefix", default="t23bot")
    ap.add_argument("--wait", type=float, default=20)
    ap.add_argument("--find-every", type=float, default=0)
    ap.add_argument("--log")
    a = ap.parse_args()
    global LOG
    if a.log:
        LOG = open(a.log, "a")
    load_enet(a.lib)
    log(f"argv: {' '.join(sys.argv[1:])}")
    (run_proxy if a.mode == "proxy" else run_ranked)(a)


if __name__ == "__main__":
    main()
