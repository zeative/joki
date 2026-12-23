"""Checks a recording of Joki's voice: is any piece repeated exactly, or is there a gap in the middle of a word?

A person never sounds exactly the same twice. A piece that is identical down to the samples means the player
stalled and kept repeating its last contents. A gap means the sound suddenly dropped to zero mid-word.
"""
import sys, wave
import numpy as np

with wave.open(sys.argv[1]) as w:
    rate, x = w.getframerate(), np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16)
x = x.astype(np.float64)
N = 96
key = np.random.default_rng(1).normal(0, 1, N)
code = np.convolve(x, key[::-1], "valid")
loud = np.sqrt(np.convolve(x**2, np.ones(N) / N, "valid")) > 200
again, seen = 0, {}
for i in range(0, len(code), 1):
    if not loud[i]:
        continue
    k = round(code[i], 3)
    j = seen.get(k)
    if j is not None and N < i - j < rate * 2 and np.array_equal(x[i : i + N], x[j : j + N]):
        again += 1
    seen[k] = i
# Natural sound fades out softly before disappearing. Sound that drops from loud to exactly zero was
# cut off.
level = np.abs(x[: len(x) // 48 * 48]).reshape(-1, 48).max(1)
holes = sum(1 for i in range(1, len(level) - 1) if level[i] == 0 and level[i - 1] > 1500)
heard = np.flatnonzero(np.abs(x) > 300)
long = (heard[-1] - heard[0]) / rate if len(heard) else 0
print(f"repeated {again * 1000 // rate} ms, gaps {holes} times, length {long:.1f} s")
