"""Run on the same filesystem as the disposable WAL. No Koris or network."""
import os
import tempfile
import time

data = b'x' * 384
with tempfile.TemporaryFile(dir='.') as f:
    fd = f.fileno()
    os.write(fd, bytes(4 * 1024 * 1024))
    os.fsync(fd)
    samples = []
    for i in range(10200):
        if os.pwrite(fd, data, i * len(data)) != len(data):
            raise IOError('short write')
        start = time.monotonic_ns()
        os.fdatasync(fd)
        if i >= 200:
            samples.append((time.monotonic_ns() - start) // 1000)
    samples.sort()
    print('fdatasync_us', *(samples[i] for i in [4999, 9899, 9989, 9999]))
