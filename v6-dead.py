"""When does the kernel receive no IPv6 packet although it sends some? Reads the log of path-probe.py."""
import sys
prev, runs = None, []
for line in open(sys.argv[1]):
    p = line.split()
    if p[1] != 'sec': continue
    t, got, sent = float(p[0]), int(p[2]), int(p[3])
    if got == 0 and sent >= 1:
        prev = [prev[0] if prev else t, t, (prev[2] if prev else 0) + sent]
    else:
        if prev and prev[1] - prev[0] >= 3: runs.append(prev)
        prev = None
for a, b, sent in runs: print('no IPv6 packet in from %.0f for %.0f s (%d sent)' % (a, b - a + 1, sent))
