"""Ruangan tiruan: yang keluar dari speaker bocor ke mikrofon, plus user yang lagi ngomong.

Baca "BlackHole 2ch" (speaker), tulis ke semua saluran "BlackHole 16ch" (mikrofon). Tiap baris di stdin
adalah alamat WAV 48 kHz omongan user, diputar saat itu juga. "BISING 0.02" nyalain AC. "TELAT 250"
bikin suara speaker-nya telat segitu milidetik, kayak monitor eksternal. "REKAM x.wav" nyimpen yang
keluar dari speaker sampai "SELESAI". Selama speaker-nya kedengeran jelas, file /tmp/speaker-bunyi ada.
"""
import os, sys, threading, time, wave
import numpy as np, sounddevice as sd

RATE, BLOCK = 48000, 480
room = np.zeros(1800, dtype=np.float32)
for ms, gain in [(4, 0.5), (7.1, -0.2), (11.3, 0.16), (17.9, 0.09), (29, -0.05), (36, 0.03)]:
    room[int(ms * RATE / 1000)] = gain
past = np.zeros(len(room) - 1, dtype=np.float32)
# Air conditioner and fan: a low rumble plus a hiss.
rng = np.random.default_rng(3)
ac = np.convolve(rng.normal(0, 1, RATE * 10), np.exp(-np.arange(400) / 90), "same") + rng.normal(0, 2.2, RATE * 10)
ac = (ac / np.sqrt(np.mean(ac**2))).astype(np.float32)
loud, turn, late = 0.0, 0, 0
FLAG = "/tmp/speaker-bunyi"
peak, taped = [0.0] * 60, None
lock, heard, user = threading.Lock(), np.zeros(0, dtype=np.float32), np.zeros(0, dtype=np.float32)


def speaker(data, frames, time, status):
    global past, heard
    data = data[:, 0]
    x = np.concatenate([past, data])
    past = x[-(len(room) - 1):]
    # A small laptop speaker is never truly linear.
    leak = np.tanh(1.4 * np.convolve(x, room, "valid")) / 1.4
    peak.append(float(np.abs(data).max()))
    del peak[0]
    if taped is not None:
        taped.append(data.copy())
    with lock:
        heard = np.concatenate([heard, leak])[-(RATE // 5 + late):]


def mic(out, frames, time, status):
    global heard, user, turn
    with lock:
        a, heard = heard[:frames], heard[frames:]
        b, user = user[:frames], user[frames:]
    mix = np.random.normal(0, 0.0008, frames).astype(np.float32)
    mix[: len(a)] += a
    mix[: len(b)] += b * 0.6
    mix += loud * ac[turn : turn + frames]
    turn = (turn + frames) % (len(ac) - 2 * BLOCK)
    out[:] = mix[:, None]


def watch():
    # Sound that is lowered because someone interrupted does not count as sounding.
    while True:
        if max(peak) > 0.12:
            open(FLAG, "w").close()
        elif os.path.exists(FLAG):
            os.remove(FLAG)
        time.sleep(0.03)


def device(name, kind):
    for i, d in enumerate(sd.query_devices()):
        if d["name"] == name and d[f"max_{kind}_channels"]:
            return i
    raise SystemExit(f"{name} nggak ada")


with sd.InputStream(RATE, BLOCK, device("BlackHole 2ch", "input"), 2, "float32", "low", callback=speaker), \
     sd.OutputStream(RATE, BLOCK, device("BlackHole 16ch", "output"), 16, "float32", "low", callback=mic):
    threading.Thread(target=watch, daemon=True).start()
    print("ruangan siap", flush=True)
    path = None
    for line in sys.stdin:
        if line.startswith("BISING"):
            loud = float(line.split()[1])
            continue
        if line.startswith("TELAT"):
            with lock:
                late = int(line.split()[1]) * RATE // 1000
                heard = np.zeros(late, dtype=np.float32)
            continue
        if line.startswith("REKAM"):
            path, taped = line.split()[1], []
            continue
        if line.startswith("SELESAI"):
            x, taped = np.concatenate(taped or [np.zeros(1)]), None
            with wave.open(path, "wb") as w:
                w.setnchannels(1), w.setsampwidth(2), w.setframerate(RATE)
                w.writeframes((np.clip(x, -1, 1) * 32767).astype(np.int16).tobytes())
            open(path + ".siap", "w").close()
            continue
        with wave.open(line.strip()) as w:
            x = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768
        with lock:
            user = np.concatenate([user, x])
