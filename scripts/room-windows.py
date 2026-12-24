"""The user in a room with one virtual cable (CI on Windows): everything that comes out of the speaker leaks into
the microphone, and so does what this program plays. Joki is told its number, so that it does not take this voice
for the sound of the computer.

Every line that is added to the given file is the path of a WAV of the user speaking, or KEYS with the numbers of
keys to press together, or END.
"""
import ctypes, os, sys, threading, time, winsound

print(os.getpid(), flush=True)
key = ctypes.windll.user32.keybd_event


def lines():
    with open(sys.argv[1], encoding="utf-8") as f:
        while True:
            line = f.readline()
            if line.endswith("\n"):
                yield line.strip()
            else:
                time.sleep(0.01)


for line in lines():
    if line == "END":
        break
    if line.startswith("KEYS"):
        keys = [int(k) for k in line.split()[1:]]
        for k in keys:
            key(k, 0, 0, 0)
            time.sleep(0.03)
        for k in reversed(keys):
            key(k, 0, 2, 0)
            time.sleep(0.03)
    elif line:
        threading.Thread(target=winsound.PlaySound, args=(line, winsound.SND_FILENAME)).start()
