# Writes a fake Claude Desktop usage history: a 5h window that started ~3h40m ago.
import json, time, sys
now = int(time.time()*1000); m = 60_000
samples = []
# previous window ending, then reset to 0 at -220 min
for i, t in enumerate(range(-300, -220, 15)): samples.append({"t": now + t*m, "u": {"fh": 70 + i*3, "sd": 12}})
for i, t in enumerate(range(-220, -3, 15)):  samples.append({"t": now + t*m, "u": {"fh": min(79, i*6), "sd": 14 + i//4}})
samples.append({"t": now - 4*m, "u": {"fh": 79, "sd": 18}})
json.dump({"version": 2, "samples": samples}, open(sys.argv[1], "w"))
