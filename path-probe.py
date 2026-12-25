"""Which path stalls? Keeps connections open over IPv6 and IPv4 and asks each one a small question every 2 s.

path-probe.py <minutes> <log file> <host>...
Asks the edge itself (/cdn-cgi/trace, /generate_204), so no application takes part. Next to it, once a second: the kernel's
counters of received and sent packets per family, the neighbour messages, and the state of the IPv6 router entry.
"""
import asyncio, socket, ssl, subprocess, sys, time

minutes, log, hosts = float(sys.argv[1]), open(sys.argv[2], 'a', buffering=1), sys.argv[3:]
end = time.time() + minutes * 60
tls = ssl.create_default_context()


def note(*words):
    print('%.2f' % time.time(), *words, file=log)


async def ask(name, family, host, path):
    request = f'GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: path-probe\r\nAccept: */*\r\n\r\n'.encode()
    while time.time() < end:
        try:
            began = time.time()
            address = (await asyncio.get_running_loop().getaddrinfo(host, 443, family=family, type=socket.SOCK_STREAM))[0][4][0]
            reader, writer = await asyncio.wait_for(asyncio.open_connection(address, 443, ssl=tls, server_hostname=host, family=family), 90)
            note('open', name, '%.3f' % (time.time() - began))
        except Exception as error:
            note('connect-failed', name, type(error).__name__, '%.1f' % (time.time() - began))
            await asyncio.sleep(2)
            continue
        try:
            while time.time() < end:
                began = time.time()
                writer.write(request)
                head = await asyncio.wait_for(reader.readuntil(b'\r\n\r\n'), 180)
                size = 0
                for line in head.lower().split(b'\r\n'):
                    if line.startswith(b'content-length:'):
                        size = int(line.split(b':')[1])
                    if line.startswith(b'transfer-encoding: chunked'):
                        size = None
                if size is None:
                    while await reader.readuntil(b'\r\n') != b'0\r\n':
                        pass
                    await reader.readuntil(b'\r\n')
                elif size:
                    await reader.readexactly(size)
                took = time.time() - began
                if took > 0.5:
                    note('stall', name, '%.2f' % took)
                await asyncio.sleep(max(0, 2 - took))
        except Exception as error:
            note('lost', name, type(error).__name__, '%.1f' % (time.time() - began))
        writer.close()


def counters():
    six = dict(line.split() for line in open('/proc/net/snmp6') if len(line.split()) == 2)
    head, values = [line.split()[1:] for line in open('/proc/net/snmp') if line.startswith('Ip:')]
    four = dict(zip(head, values))
    keys = ('Ip6InReceives', 'Ip6OutRequests', 'Icmp6InNeighborSolicits', 'Icmp6OutNeighborAdvertisements', 'Icmp6OutNeighborSolicits', 'Icmp6InNeighborAdvertisements')
    return [int(six[k]) for k in keys] + [int(four['InReceives']), int(four['OutRequests'])]


async def count():
    before = counters()
    while time.time() < end:
        await asyncio.sleep(1 - time.time() % 1)
        now = counters()
        router = subprocess.run(['ip', '-6', 'neigh', 'show', 'fe80::1', 'dev', 'eth0'], capture_output=True, text=True).stdout.split()
        note('sec', *[b - a for a, b in zip(before, now)], router[-1] if router else 'none')
        before = now


async def main():
    jobs = [count()]
    for host in hosts:
        path = '/generate_204' if 'gstatic' in host else '/cdn-cgi/trace'
        for family, label in ((socket.AF_INET6, 'v6'), (socket.AF_INET, 'v4')):
            for number in (1, 2):
                jobs.append(ask(f'{label}-{number}-{"google" if "gstatic" in host else "relay"}', family, host, path))
    await asyncio.gather(*jobs)


asyncio.run(main())
