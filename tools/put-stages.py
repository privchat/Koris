"""Single-writer diagnostic only. Join completed puts in order and reject incomplete samples."""
from pathlib import Path
import csv
import sys

names = 'in propose raft append sync synced apply reply out'.split()
origin = None
events = []
current = None
for line in Path(sys.argv[1]).read_text().splitlines():
    if line.startswith("KP_ORIGIN "):
        if origin is not None:
            raise ValueError("multiple server origins")
        origin = int(line.split()[1])
    if not line.startswith("KP "):
        continue
    _, stamp, name = line.split()
    if name == "in":
        current = {}
    if current is None:
        continue
    if name in current:
        current["mixed"]=True
    current[name] = int(stamp)
    if name == 'out':
        if 'propose' in current:
            events.append(None if "mixed" in current or not all(k in current for k in names) else [current[k] for k in names])
        current = None
latencies = list(map(int,Path(sys.argv[2]).read_text().splitlines()))
if len(events)!=10200 or len(latencies)!=10000:
    raise ValueError((len(events),len(latencies)))
out=csv.writer(sys.stdout)
out.writerow(['put','total_us','dispatch','queue','raft_to_wal','append','sync','commit','apply_reply','encode','transport_residual','in_ns','out_ns'])
for i,(ts,total) in enumerate(zip(events[200:],latencies)):
    if ts is None:
        out.writerow([i,total]+[""]*11)
        continue
    if ts != sorted(ts):
        raise ValueError((i,ts))
    parts=[(b-a)/1000 for a,b in zip(ts,ts[1:])]
    out.writerow([i,total,*parts,round(total-sum(parts),3),
                  origin+ts[0] if origin else "", origin+ts[-1] if origin else ""])
