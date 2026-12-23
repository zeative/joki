"""Judge: looks at the finished result, not at what Joki says.
   judge.py <minimum passing score> <the task> <extra criteria> <image or video...>"""
import base64, json, os, re, subprocess, sys, tempfile, urllib.request

least, task, extra, files = float(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4:]
shots, notes = [], []
for f in files:
    if not os.path.exists(f):
        print("missing", f); sys.exit(1)
    d = tempfile.mkdtemp(); out = f"{d}/a.jpg"
    if f.endswith((".mp4", ".mov", ".m4v")):
        long = float(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", f]))
        n = min(36, max(8, int(long * 2)))
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", f, "-vf", f"fps={n / long},scale=300:-2,tile=6x{-(-n // 6)}", "-frames:v", "1", "-q:v", "3", out], check=True)
        cuts = subprocess.run(["ffmpeg", "-i", f, "-vf", "select='gt(scene,0.22)',showinfo", "-f", "null", "-"], capture_output=True, text=True).stderr
        cuts = [float(x) for x in re.findall(r"pts_time:([\d.]+)", cuts)]
        loud = re.findall(r"(mean_volume|max_volume): ([-\d.]+)", subprocess.run(["ffmpeg", "-i", f, "-af", "volumedetect", "-f", "null", "-"], capture_output=True, text=True).stderr)
        notes.append(f"{os.path.basename(f)}: {long:.2f} seconds, frames every {long / n:.2f} s in reading order. Cuts at {cuts}. Sound: {loud or 'none'}")
    else:
        subprocess.run(["sips", "-s", "format", "jpeg", "-Z", "1400", f, "--out", out], check=True, capture_output=True)
        notes.append(os.path.basename(f))
    shots.append(base64.b64encode(open(out, "rb").read()).decode())
ask = f"""You are a strict professional reviewer. Someone asked for this: {task!r}. Judge only the finished result shown here.
Facts: {'; '.join(notes)}. {extra}
Score 1 to 10, where 10 is what a good paid professional delivers, 7 is good enough to publish, 4 is a clumsy beginner. Check that everything asked for is there.
Reply with JSON only: {{"score": 0, "good": ["..."], "weak": ["..."]}}"""
body = {"model": "claude-opus-5-5", "max_tokens": 3000, "output_config": {"effort": "low"},
        "messages": [{"role": "user", "content": [*[{"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": s}} for s in shots], {"type": "text", "text": ask}]}]}
req = urllib.request.Request("https://api.anthropic.com/v1/messages", json.dumps(body).encode(), {"x-api-key": os.environ["JOKI_KEY"], "anthropic-version": "2023-06-01", "content-type": "application/json"})
said = "".join(b.get("text", "") for b in json.load(urllib.request.urlopen(req, timeout=180))["content"])
v = json.loads(said[said.index("{"):said.rindex("}") + 1])
print("judge:", json.dumps(v, ensure_ascii=False))
json.dump(v, open("evidence/judge.json", "w"), ensure_ascii=False)
sys.exit(0 if v["score"] >= least else 1)
