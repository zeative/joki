"""Ruangan tiruan: yang keluar dari speaker bocor ke mikrofon, plus user yang lagi ngomong.

Baca "BlackHole 16ch" (speaker), tulis ke "BlackHole 2ch" (mikrofon). Tiap baris di stdin
adalah file audio user yang diputar saat itu juga.
"""
import subprocess, sys, threading, wave
import numpy as np, sounddevice as sd

RATE, BLOCK = 48000, 480
room = np.zeros(1800, dtype=np.float32)
for ms, gain in [(4, 0.5), (7.1, -0.2), (11.3, 0.16), (17.9, 0.09), (29, -0.05), (36, 0.03)]:
    room[int(ms * RATE / 1000)] = gain
past = np.zeros(len(room) - 1, dtype=np.float32)
lock, heard, user = threading.Lock(), np.zeros(0, dtype=np.float32), np.zeros(0, dtype=np.float32)


def speaker(data, frames, time, status):
    global past, heard
    x = np.concatenate([past, data[:, 0]])
    past = x[-(len(room) - 1):]
    # Speaker laptop kecil nggak pernah benar-benar linear.
    leak = np.tanh(1.4 * np.convolve(x, room, "valid")) / 1.4
    with lock:
        heard = np.concatenate([heard, leak])[-RATE // 5:]


def mic(out, frames, time, status):
    global heard, user
    with lock:
        a, heard = heard[:frames], heard[frames:]
        b, user = user[:frames], user[frames:]
    mix = np.random.normal(0, 0.0008, frames).astype(np.float32)
    mix[: len(a)] += a
    mix[: len(b)] += b * 0.6
    out[:] = mix[:, None]


def device(name, kind):
    for i, d in enumerate(sd.query_devices()):
        if d["name"] == name and d[f"max_{kind}_channels"]:
            return i
    raise SystemExit(f"{name} nggak ada")


with sd.InputStream(RATE, BLOCK, device("BlackHole 16ch", "input"), 2, "float32", "low", callback=speaker), \
     sd.OutputStream(RATE, BLOCK, device("BlackHole 2ch", "output"), 2, "float32", "low", callback=mic):
    print("ruangan siap", flush=True)
    for line in sys.stdin:
        wav = "/tmp/user.wav"
        subprocess.run(["say", "-o", wav, "--data-format=LEI16@48000", line.strip()], check=True)
        with wave.open(wav) as w:
            x = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768
        with lock:
            user = np.concatenate([user, x])
