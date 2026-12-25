#!/usr/bin/env python3
"""Compares what a page looks like at the end with what was asked: judge.py <task> <folder>"""
import json, os, re, sys

task, out = sys.argv[1:]


def state(name):
    p = os.path.join(out, name + ".json")
    return json.load(open(p)) if os.path.exists(p) else {}


def digits(s):
    return re.sub(r"\D", "", s or "")


def near(a, b, most=3):
    return a is not None and abs(a - b) <= most


checks = {}
if task == "form":
    s = state("form")
    get = lambda k: (s.get(k) or "").strip()
    checks = {
        # Both ways to split it are fine.
        "name": f'{get("first")} {get("last")}' == "Ratna Wulandari Hadi" and bool(get("last")),
        "company": get("company") == "PT Lintas Samudra Niaga", "phone": digits(get("phone")).removeprefix("62") == "81277453390",
        "email": get("email") == "ratna.wh@lintassamudra.co.id", "address": "Kenanga Raya No. 18" in get("address"),
        "city": get("city") == "Semarang", "zip": get("zip") == "50134", "born": get("born") == "09/08/1991",
        "start": get("start") == "2027-1-15", "plan": get("plan") == "Bisnis", "cycle": get("cycle") == "Triwulan",
        "no technician": s.get("fit") is False, "saved": s.get("saved") is True,
    }
elif task == "board":
    s = state("board")
    checks = {
        # Everything of this year that is not finished yet.
        "urgent": set(s.get("Mendesak", [])) == {"Sertifikat hampir habis", "Perbaiki halaman harga", "Audit kontras warna", "Video peluncuran", "Uji beban server"},
        "the rest stays": set(s.get("Selesai", [])) == {"Logo baru", "Survei pengguna"} and "Terjemahan bahasa Jepang" in s.get("Antrean", []) and "Migrasi pembayaran" in s.get("Dikerjakan", []),
    }
elif task == "seats":
    s = state("seats")
    p = s.get("pick", [])
    row = {x[0] for x in p}
    n = sorted(int(x[1:]) for x in p)
    checks = {"four seats": len(p) == 4, "one row": len(row) == 1, "next to each other": n == list(range(n[0], n[0] + 4)) if n else False,
              "not in the front": not row & set("AB"), "booked": s.get("booked") is True}
elif task == "studio":
    s = state("studio")
    checks = {"Brillo 35": near(s.get("Brillo"), 35), "Contraste -20": near(s.get("Contraste"), -20), "Calidez 60": near(s.get("Calidez"), 60),
              "tags": sorted(s.get("etiquetas", [])) == ["atardecer", "mar"], "exported": s.get("exportado") is True}
elif task == "fleet":
    s = state("fleet")
    want = [[n, "Escalated"] for n in sorted(s.get("late", [])[:3])]
    checks = {"the three biggest late ones": bool(want) and s.get("changed") == want}
for name, ok in checks.items():
    print("ok  " if ok else "FAIL", name)
print("SCORE", task, f"{sum(checks.values())}/{len(checks)}" if checks else "by eye", json.dumps(state(task), ensure_ascii=False)[:600])
