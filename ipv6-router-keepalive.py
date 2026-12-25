"""Keeps this host's global IPv6 address in the router's neighbour table.

The router forgets the entry now and then, and drops every IPv6 packet for this host until one side asks again. This asks
the router for its link address every few seconds, from the global address, so the router keeps learning where the host is.
It changes no setting. When the address or the route changes, it exits and systemd starts it again.

ipv6-router-keepalive.py <device> <seconds between questions>
"""
import fcntl, ipaddress, json, socket, struct, subprocess, sys, time

dev, every = sys.argv[1], float(sys.argv[2])


def ip6(*args):
    return json.loads(subprocess.run(['ip', '-6', '-j', *args], capture_output=True, text=True, check=True).stdout)


def path():
    router = ip6('route', 'show', 'default', 'dev', dev)[0]['gateway']
    source = next(a['local'] for a in ip6('addr', 'show', 'dev', dev, 'scope', 'global')[0]['addr_info'] if a.get('local'))
    return ipaddress.IPv6Address(router), source


router, source = path()
group = ipaddress.IPv6Address(int(ipaddress.IPv6Address('ff02::1:ff00:0')) | (int(router) & 0xFFFFFF))
index = socket.if_nametoindex(dev)
sock = socket.socket(socket.AF_INET6, socket.SOCK_RAW, socket.IPPROTO_ICMPV6)
sock.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_MULTICAST_HOPS, 255)
sock.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_MULTICAST_IF, index)
sock.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_MULTICAST_LOOP, 0)
sock.bind((source, 0, 0, 0))
link = fcntl.ioctl(sock.fileno(), 0x8927, struct.pack('256s', dev.encode()))[18:24]
packet = struct.pack('!BBHI', 135, 0, 0, 0) + router.packed + b'\x01\x01' + link

checked = time.monotonic()
while True:
    sock.sendto(packet, (str(group), 0, 0, index))
    if time.monotonic() - checked > 60:
        checked = time.monotonic()
        if path() != (router, source):
            sys.exit('the address or the route changed')
    time.sleep(every)
