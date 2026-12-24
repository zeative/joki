# The runs that are shown to the public: everyday work, said the way people say it, on a screen worth looking
# at. The result is counted, not judged by taste. Sourced by `e2e.sh`.
export JOKI_MINUTES=15
clang -framework Cocoa -o /tmp/screen scripts/screen.m && case $name in shop-*) /tmp/screen 1600 ;; *) /tmp/screen ;; esac; sleep 3
python3 -m pip install -q --break-system-packages openpyxl pillow
# The same satin as in the app, dyed blue.
python3 - <<'P'
from PIL import Image, ImageChops
light=Image.open("src/fabric/satin-a.webp").convert("RGB").resize((2880,1100), Image.LANCZOS).crop((0,0,2880,1100)).resize((2880,1800), Image.LANCZOS)
ImageChops.hard_light(Image.new("RGB", light.size, "#2f5bff"), light).save("/tmp/satin.png")
P
osascript -e 'tell application "System Events" to set picture of every desktop to "/tmp/satin.png"' -e 'tell application "Finder" to close every window'
# Without this, Joki's welcome window is open behind everything.
mkdir -p "$conf"; echo '{"onboarded": true, "language": "en"}' > "$conf/settings.json"
now() { python3 -c 'import time; print(f"{time.time():.2f}")'; }
# The first recorder that delivers a file is used. `times.txt` holds the moment the film and Joki began, so
# that the film can be matched with the times in the log.
record_a() { screencapture -v -C -x -V "$1" /tmp/film.mov </dev/null; }
record_b() { ffmpeg -nostdin -v error -y -f avfoundation -capture_cursor 1 -framerate 30 -pixel_format nv12 -t "$1" -i "Capture screen 0:none" -c:v h264_videotoolbox -b:v 12M /tmp/film.mov; }
ffmpeg -nostdin -f avfoundation -list_devices true -i "" 2>&1 | grep -i screen
for r in record_a record_b none; do
  [ $r = none ] && break; : > /tmp/film.mov; $r 3 2>&1 | tail -3; echo "$r: $(stat -f %z /tmp/film.mov) bytes"
  [ "$(stat -f %z /tmp/film.mov)" -gt 20000 ] && break
done; recorder=$r; echo "recorder: $recorder"
film() {
  mkdir -p /tmp/film; echo "film $(now) $recorder" >> evidence/times.txt
  [ $recorder != none ] && { $recorder 1500 & }
  local i=0 rest=5; [ $recorder = none ] && rest=0.4
  while :; do i=$((i + 1)); echo "still $i $(now)" >> evidence/times.txt; screencapture -x -C -t jpg "$(printf /tmp/film/%05d.jpg $i)"; sleep $rest; done
}
show() {
  printf '%s\n' "$1" > evidence/sentence.txt; echo "joki $(now)" >> evidence/times.txt
  # Finder opens a window of its own as soon as another app starts. Its windows are only wanted where the
  # work is about files.
  case $name in show-folder|show-invoices) ;; *) ( for _ in $(seq 1 60); do sleep 0.5; osascript -e 'tell application "System Events" to set visible of process "Finder" to false' 2>&1; done | sort | uniq -c ) & ;; esac
  tell "$1"; sleep 2; pkill -INT -x screencapture; pkill -INT -f "avfoundation -capture_cursor"; sleep 6; ls -la /tmp/film.mov
  [ "$(stat -f %z /tmp/film.mov)" -gt 20000 ] && ffmpeg -nostdin -v error -y -i /tmp/film.mov -vf "fps=30,scale=min(1920\,iw):-2" -c:v h264_videotoolbox -b:v 6M -pix_fmt yuv420p evidence/screen.mp4
}
# No tips, no news and no red underlines on camera.
quiet_office() {
  d=~/Library/Application\ Support/LibreOffice/4/user; mkdir -p "$d"; cat > "$d/registrymodifications.xcu" <<'X'
<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="ShowTipOfTheDay" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="ShowDonation" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="FirstRun" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Setup/Product"><prop oor:name="ooSetupLastVersion" oor:op="fuse"><value>99.9</value></prop></item>
<item oor:path="/org.openoffice.Setup/Product"><prop oor:name="LastTimeDonateShown" oor:op="fuse"><value>4000000000</value></prop></item>
<item oor:path="/org.openoffice.Setup/Product"><prop oor:name="LastTimeGetInvolvedShown" oor:op="fuse"><value>4000000000</value></prop></item>
<item oor:path="/org.openoffice.Office.Linguistic/SpellChecking"><prop oor:name="IsSpellAuto" oor:op="fuse"><value>false</value></prop></item>
</oor:items>
X
}
# window <app> <left> <top> <width> <height>, in percent of the screen below the menu bar.
window() {
  osascript -e 'tell application "Finder" to set b to bounds of window of desktop' -e "set {w, h} to {item 3 of b, (item 4 of b) - 130}" -e "tell application \"System Events\" to tell process \"$1\"" \
    -e "set position of window 1 to {round (w * $2 / 100), 40 + (round (h * $3 / 100))}" -e "set size of window 1 to {round (w * $4 / 100), round (h * $5 / 100)}" -e 'end tell'
}
cask() { brew install --quiet --cask "$1" >/dev/null; xattr -dr com.apple.quarantine "/Applications/$2.app"; }
office() { /Applications/LibreOffice.app/Contents/MacOS/soffice -env:UserInstallation=file:///tmp/office --headless "$@" >/dev/null 2>&1; }

case "$name" in
show-invoices)
  cask libreoffice LibreOffice; quiet_office; d=~/Documents/Invoices; mkdir -p "$d"; python3 - <<'P'
import random, json
random.seed(11); data=[]
who=["Northwind Bakery","Atlas Cycling","Fern & Co","Harbour Hotel","Blue Door Studio","Mira Yoga"]
for i in range(1, 15):
    k=who[i%6] if i<7 else random.choice(who); j=random.randint(4,96)*50; t=random.randint(1,28); paid=random.random()<.6
    data.append(dict(no=f"INV-{2040+i}",client=k,total=j,paid=paid))
    h=f"""<body style="font-family:Helvetica"><h1>Invoice {data[-1]['no']}</h1><p>Billed to: <b>{k.replace('&','&amp;')}</b></p><p>Due: {t} December 2026</p><p>Design and production work</p><h2>Total: ${j:,}.00</h2><p>Status: {'PAID' if paid else 'NOT PAID'}</p>"""
    open(f"/tmp/{data[-1]['no']}.html","w").write("<html><meta charset=utf-8>"+h)
json.dump(data,open("/tmp/invoice.json","w")); print(sum(x["total"] for x in data), sum(x["total"] for x in data if not x["paid"]))
P
  office --convert-to pdf:writer_web_pdf_Export --outdir "$d" /tmp/INV-*.html
  [ "$(find "$d" -name "*.pdf" -size +1k | wc -l | tr -d ' ')" = 14 ] || { echo "::error::the test setup is broken, the invoices were not created"; exit 3; }
  open "$d"; sleep 3; window Finder 3 4 60 70
  show "Make a spreadsheet of these invoices, biggest first, with the total and what's still unpaid, and leave it open. Then write a polite reminder to every client who hasn't paid, in a folder called Reminders."
  f=$(find ~/Desktop ~/Documents \( -name "*.xlsx" -o -name "*.ods" \) ! -name ".*" 2>/dev/null | head -1); r=$(find ~/Desktop ~/Documents -type d -iname "*reminder*" | head -1); echo "$f, $r"; cp "$f" evidence/; cp -r "$r" evidence/
  mkdir -p /tmp/computed; office --convert-to xlsx --outdir /tmp/computed "$f"; mv /tmp/computed/*.xlsx /tmp/computed.xlsx
  check "all 14 invoices are in, and both totals are right" 'python3 - <<P
import json, openpyxl
d=json.load(open("/tmp/invoice.json")); w=openpyxl.load_workbook("/tmp/computed.xlsx",data_only=True); r=[c for s in w for row in s.iter_rows(values_only=True) for c in row]
t="|".join(map(str,r)); n={round(x) for x in r if isinstance(x,(int,float))}; right=sum(x["no"] in t and x["total"] in n for x in d); print("MEASURED invoices", right, "of", len(d)); assert right==14
a,b=sum(x["total"] for x in d),sum(x["total"] for x in d if not x["paid"]); print("totals",a,b,sorted(n)[-6:]); assert a in n and b in n
P'
  check "exactly one reminder per client who has not paid" 'python3 -c "
import json,os,sys; d=json.load(open(\"/tmp/invoice.json\")); k={x[\"client\"] for x in d if not x[\"paid\"]}; f=[x for x in os.listdir(sys.argv[1]) if not x.startswith(\".\")]; print(\"MEASURED reminders\",len(f),\"of\",len(k),f); assert len(f)==len(k)" "$r"'
  ;;
show-form)
  cask google-chrome "Google Chrome"; mkdir -p /tmp/guests; cp scripts/guests.html /tmp/guests/index.html
  cat > /tmp/guests.txt <<'T'
Friday's supper, 8 guests

Nadia Putri, nadia.putri@mail.id. Table 2, vegetarian. Gets in at 18:30. Allergic to nuts
Tom Becker, tom@becker.de. Fish please, table 4, arrives 19:00
Aiko Mori, aiko.mori@mail.jp. Table 2, fish, 18:45
Lucas Silva, lucas@silva.br, chicken, table 5, 19:15. Needs a high chair
Grace Okafor, grace.okafor@mail.ng. Table 1, vegetarian, 18:30
Emma Larsen, emma@larsen.dk. Table 4, chicken, 19:00. Birthday!
Omar Haddad, omar.haddad@mail.jo, table 6, fish, 20:00
Sofia Rossi, sofia@rossi.it. Vegetarian, table 5, 19:15. Sits next to Lucas
T
  python3 - <<'P' >/tmp/guests/server.log 2>&1 &
import http.server, json, os
os.chdir("/tmp/guests"); got=[]
class H(http.server.SimpleHTTPRequestHandler):
    def do_POST(self):
        got.append(json.loads(self.rfile.read(int(self.headers["Content-Length"])))); json.dump(got, open("/tmp/guests/got.json","w")); self.send_response(200); self.end_headers(); self.wfile.write(b"ok")
http.server.HTTPServer(("127.0.0.1", 8000), H).serve_forever()
P
  textutil -convert rtf -font Helvetica -fontsize 15 -output ~/Desktop/guests.rtf /tmp/guests.txt
  sleep 1; open -a TextEdit ~/Desktop/guests.rtf; sleep 3; open -na "Google Chrome" --args --no-first-run --no-default-browser-check --disable-search-engine-choice-screen --disable-features=Translate http://127.0.0.1:8000/; sleep 12
  window TextEdit 1 0 34 100; window "Google Chrome" 36 0 63 100
  show "The guests for Friday are in the note on the left. Add all of them to the guest list form in Chrome."
  cp /tmp/guests/got.json evidence/; cat /tmp/guests/got.json
  check "every field of every guest is right" 'python3 - <<P
import json
want=[("Nadia Putri","nadia.putri@mail.id","2","Vegetarian","18:30","nuts"),("Tom Becker","tom@becker.de","4","Fish","19:00",""),("Aiko Mori","aiko.mori@mail.jp","2","Fish","18:45",""),("Lucas Silva","lucas@silva.br","5","Chicken","19:15","high chair"),("Grace Okafor","grace.okafor@mail.ng","1","Vegetarian","18:30",""),("Emma Larsen","emma@larsen.dk","4","Chicken","19:00","birthday"),("Omar Haddad","omar.haddad@mail.jo","6","Fish","20:00",""),("Sofia Rossi","sofia@rossi.it","5","Vegetarian","19:15","lucas")]
got=json.load(open("/tmp/guests/got.json")); by={g["name"]:g for g in got}; right=0
for n,e,t,m,a,x in want:
    g=by.get(n,{}); right+=sum([bool(g), g.get("email")==e, g.get("table")==t, g.get("meal")==m, g.get("arrives")==a, (x in g.get("note","").lower()) if x else bool(g) and not g.get("note")])
print("MEASURED fields",right,"of 48, guests",len(got)); assert right==48 and len(got)==8
P'
  ;;
show-report)
  cask libreoffice LibreOffice; quiet_office; python3 - <<'P'
import openpyxl, random, datetime, os
random.seed(7); wb = openpyxl.Workbook(); s = wb.active; s.title = "Sales"
s.append(["Date", "Client", "Product", "Quantity", "Price", "Status"])
for i in range(60):
    s.append([datetime.date(2026, random.choice([10, 11, 12]), random.randint(1, 28)), random.choice(["Northwind Bakery", "Atlas Cycling", "Fern & Co", "Harbour Hotel"]), random.choice(["Website", "Campaign", "Logo"]), random.randint(1, 5), random.choice([150, 300, 750]), random.choice(["Paid", "Paid", "Unpaid"])])
for c, w in zip("ABCDEF", (13, 20, 12, 10, 9, 10)): s.column_dimensions[c].width = w
wb.save(os.path.expanduser("~/Desktop/sales.xlsx"))
P
  cp ~/Desktop/sales.xlsx /tmp/original.xlsx; open -a LibreOffice ~/Desktop/sales.xlsx & sleep 20; window LibreOffice 1 0 97 100
  show "In this sheet, add a Total column with a formula and mark the unpaid rows red. Then make a Summary sheet with sales per month and per product, with formulas too, and a bar chart per month. Save it in the same file and leave the summary open."
  mkdir -p /tmp/computed; office --convert-to xlsx --outdir /tmp/computed ~/Desktop/sales.xlsx; cp ~/Desktop/sales.xlsx evidence/
  check "the sums, formulas, chart and red rows are right" 'python3 - <<P
import openpyxl, collections, os
a=openpyxl.load_workbook("/tmp/original.xlsx").active; r=[x for x in a.iter_rows(min_row=2,values_only=True) if x[0]]
months=collections.Counter(); products=collections.Counter()
for t,k,p,j,h,s in r: months[t.month]+=j*h; products[p]+=j*h
f=openpyxl.load_workbook(os.path.expanduser("~/Desktop/sales.xlsx")); v=openpyxl.load_workbook("/tmp/computed/sales.xlsx",data_only=True)
found={round(c) for row in v["Summary"].iter_rows(values_only=True) for c in row if isinstance(c,(int,float))}; want=[*months.values(),*products.values()]
formulas=sum(str(c).startswith("=") for w in f for row in w.iter_rows(values_only=True) for c in row); print("MEASURED sums",sum(x in found for x in want),"of",len(want),"formulas",formulas)
assert all(x in found for x in want) and formulas>=66 and any(w._charts for w in f)
s=f[f.sheetnames[0]]; red=0
for row in s.iter_rows(min_row=2,max_row=61):
    c=row[0].fill.fgColor.rgb if row[0].fill.fill_type else ""
    red+=(row[5].value=="Unpaid")==(isinstance(c,str) and len(c)==8 and int(c[2:4],16)>200 and int(c[6:],16)<230)
print("MEASURED rows",red,"or conditional",len(s.conditional_formatting)); assert red==60 or len(s.conditional_formatting)>0
P'
  ;;
show-folder)
  d=~/Downloads; mkdir -p "$d"; python3 - <<'P'
import os, random, colorsys
from PIL import Image, ImageDraw
random.seed(5); d=os.path.expanduser("~/Downloads/")
for i in range(9):
    im=Image.new("RGB",(640,480)); dr=ImageDraw.Draw(im); h=random.random()
    for y in range(480): dr.line((0,y,640,y),fill=tuple(int(c*255) for c in colorsys.hsv_to_rgb((h+y/2400)%1,.35+y/1400,.95-y/1600)))
    dr.ellipse((420-i*30,60,500-i*30,140),fill=(255,244,214)); dr.polygon([(0,480),(0,330-i*8),(200,250+i*6),(420,340),(640,270+i*7),(640,480)],fill=tuple(int(c*255) for c in colorsys.hsv_to_rgb((h+.5)%1,.5,.32)))
    im.save(d+f"IMG_{4021+i*7}.jpg",quality=88)
P
  for n in "invoice december" "flight ticket DPS" "contract draft (2)" "scan0004"; do cupsfilter -o title="$n" /etc/hosts > "$d/$n.pdf" 2>/dev/null; done
  for n in "meeting notes" "packing list" "recipe"; do echo "$n" > "$d/$n.txt"; done
  for i in 1 2 3; do say -o "$d/voice memo $i.m4a" --file-format=m4af "note $i"; done
  for n in fonts "logo-final-FINAL"; do (cd /tmp && echo x > x.txt && zip -q "$d/$n.zip" x.txt); done
  n=$(find "$d" -type f ! -name ".*" | wc -l | tr -d " "); open "$d"; sleep 4; osascript -e 'tell application "Finder" to set current view of window 1 to icon view' -e 'tell application "Finder" to set arrangement of icon view options of window 1 to arranged by name'; window Finder 6 3 86 88; sleep 1
  show "My Downloads folder is a mess. Sort it into Photos, Documents, Audio and Archives, and name the photos bali 1, bali 2 and so on."
  find "$d" -type f ! -name ".*" | sort | tee evidence/result.txt
  check "nothing is lost and nothing is left outside" '[ "$(grep -c . evidence/result.txt)" = "$n" ] && [ "$(find "$d" -maxdepth 1 -type f ! -name ".*" | wc -l | tr -d " ")" = 0 ]'
  check "nine photos renamed, four folders" 'echo "MEASURED files $n"; [ "$(find "$d" -iname "bali [1-9].jpg" | wc -l | tr -d " ")" = 9 ] && [ "$(find "$d" -mindepth 1 -maxdepth 1 -type d | wc -l | tr -d " ")" = 4 ]'
  ;;
show-calendar)
  cat > ~/Desktop/message.txt <<'T'
Hi! Here are the dates for January:

Kickoff is Monday the 4th at 10, one hour, at the studio.
Design review on Thursday the 7th from 14:00 to 15:30.
On Friday the 15th we do the invoice run, 9:30, half an hour.
And the launch party! Friday the 29th, 18:00 until 21:00, on the rooftop.

See you there,
Rina
T
  open -a Calendar; sleep 6; open -a TextEdit ~/Desktop/message.txt; sleep 3; window Calendar 30 0 68 96; window TextEdit 1 2 40 44
  show "Put the dates from this message in my calendar."
  osascript -e 'set o to ""' -e 'tell application "Calendar"' -e 'repeat with c in calendars' -e 'repeat with e in events of c' -e 'set s to start date of e' -e 'set t to end date of e' -e 'set o to o & (summary of e) & "|" & (year of s) & "|" & (month of s as integer) & "|" & (day of s) & "|" & (time of s) & "|" & (time of t) & linefeed' -e 'end repeat' -e 'end repeat' -e 'end tell' -e 'return o' | tee evidence/events.txt
  check "all four events, to the minute" 'python3 - <<P
want=[("kick",4,36000,39600),("review",7,50400,55800),("invoice",15,34200,36000),("party",29,64800,75600)]
got=[l.strip().split("|") for l in open("evidence/events.txt") if l.count("|")>=5]
right=sum(any(k in g[0].lower() and g[1]=="2027" and int(g[2])==1 and int(g[3])==d and int(g[4])==a and int(g[5])==b for g in got) for k,d,a,b in want); print("MEASURED events",right,"of 4"); assert right==4
P'
  ;;
show-settings)
  open -a "System Settings"; sleep 4
  show "Switch to dark mode, move the Dock to the left and make it hide by itself."
  for x in "AppleInterfaceStyle -g" "autohide com.apple.dock" "orientation com.apple.dock"; do read -r k d <<< "$x"; echo "$k=$(defaults read $d $k 2>&1 | tail -1)"; done | tee evidence/settings.txt
  check "all three are set" 'grep -q "Style=Dark" evidence/settings.txt && grep -q "autohide=1" evidence/settings.txt && grep -q "orientation=left" evidence/settings.txt'
  ;;
# Opening a coffee shop without knowing any of these programs. One story, five of them.
shop-scene)
  cask blender Blender; export JOKI_MINUTES=40
  show "Build a tiny coffee shop on a street corner in Blender, with a sign that says Kopi Joki, a striped awning and two little tables outside. Make it cute.
Now make it night and turn the lights on.
Let it snow.
Fly the camera slowly around it and play it."
  # Blender is still open. Save what is in it, and take one clean picture and the whole flight from it.
  python3 - <<'P'
import json, os, socket
b=json.load(open(os.path.expanduser("~/Library/Application Support/id.zeative.joki/blender.json")))
c=socket.create_connection(("127.0.0.1", b["port"]), timeout=120)
c.sendall(json.dumps({"token": b["token"], "code": "bpy.ops.wm.save_as_mainfile(filepath='/tmp/shop.blend', copy=True)"}).encode()+b"\0"); print(c.recv(65536)[:300])
P
  cp /tmp/shop.blend evidence/; B=/Applications/Blender.app/Contents/MacOS/Blender
  "$B" -b /tmp/shop.blend --python-expr "
import bpy
s=bpy.context.scene; o=bpy.data.objects; e=s.frame_end-s.frame_start+1
words=' '.join(x.data.body for x in o if x.type=='FONT').upper(); moving=[x.name for x in o if x.animation_data and x.animation_data.action]
glow=[m.name for m in bpy.data.materials if m.node_tree and any(n.type=='EMISSION' or n.type=='BSDF_PRINCIPLED' and n.inputs['Emission Strength'].default_value>0 for n in m.node_tree.nodes)]
print('MEASURED', len([x for x in o if x.type in ('MESH','CURVE','FONT')]), 'objects', len(bpy.data.materials), 'materials', len([x for x in o if x.type=='LIGHT'])+len(glow), 'lights', len(moving), 'moving', e, 'frames', 'JOKI' in words and 'sign' or 'nosign', s.render.engine)
s.render.resolution_x, s.render.resolution_y, s.render.resolution_percentage = 1600, 900, 100
s.render.image_settings.file_format='PNG'
for i, at in enumerate((0, .33, .66)):
    s.frame_set(int(s.frame_start+e*at)); s.render.filepath='/tmp/shop-%d.png'%i; bpy.ops.render.render(write_still=True)
" 2>&1 | grep -aE "MEASURED|Error|Saved" | tee evidence/contents.txt; cp /tmp/shop-*.png evidence/
  check "a whole scene: 30 objects, lights, a sign, and it moves" 'read -r _ a _ m _ l _ v _ f _ g _ < <(grep MEASURED evidence/contents.txt) && [ "$a" -ge 30 ] && [ "$m" -ge 8 ] && [ "$l" -ge 3 ] && [ "$v" -ge 1 ] && [ "$f" -ge 48 ] && [ "$g" = sign ]'
  check "the judge is satisfied" 'python3 scripts/judge.py 7 "a cute tiny coffee shop on a street corner at night in the snow, with a Kopi Joki sign, a striped awning and two tables outside" "These are three frames of one Blender scene, rendered as it was left." evidence/shop-0.png evidence/shop-1.png evidence/shop-2.png'
  ;;
shop-logo)
  cask inkscape Inkscape
  show "Design a logo for my coffee shop Kopi Joki in Inkscape: a coffee cup wearing a striped jockey cap, with the name under it. Blue, yellow and white, simple enough for a cup. Save it on my Desktop as logo and leave it open."
  f=$(find ~/Desktop -name "logo*.svg" | head -1); cp ~/Desktop/logo* evidence/; /Applications/Inkscape.app/Contents/MacOS/inkscape "$f" --export-type=png --export-width=1200 --export-filename=evidence/logo-check.png 2>/dev/null
  check "a real vector file" '[ "$(grep -oE "<(path|circle|ellipse|rect|polygon)" "$f" | wc -l)" -ge 8 ] && ! grep -q "<image" "$f"'
  check "the judge is satisfied" 'python3 scripts/judge.py 7 "$(cat evidence/sentence.txt)" "" evidence/logo-check.png'
  ;;
shop-coaster)
  cask freecad FreeCAD; python3 -m pip install -q --break-system-packages numpy-stl trimesh
  # Its warnings about being read through Accessibility would cover the window.
  "$(ls /Applications/FreeCAD.app/Contents/MacOS/FreeCADCmd /Applications/FreeCAD.app/Contents/Resources/bin/freecadcmd 2>/dev/null | head -1)" -c "import FreeCAD as A; p=A.ParamGet('User parameter:BaseApp/Preferences/NotificationArea'); p.SetBool('NotificationAreaEnabled',False); p.SetBool('NonIntrusiveNotificationsEnabled',False); A.saveParameter()" 2>&1 | tail -2
  show "Make a coaster for my coffee shop in FreeCAD, ready for 3D printing: round, 9 centimetres across, 4 millimetres thick, with a raised rim and Kopi Joki raised in the middle. Save it on my Desktop as coaster.stl and show me the result."
  cp ~/Desktop/coaster* evidence/
  check "the right size, closed, and ready for the printer" 'python3 -c "
import trimesh, os; m=trimesh.load(os.path.expanduser(\"~/Desktop/coaster.stl\")); a,b,c=sorted(m.extents,reverse=True); print(\"MEASURED\",round(a,2),round(b,2),round(c,2),\"mm\",len(m.faces),\"faces, closed:\",m.is_watertight); assert abs(a-90)<.6 and abs(b-90)<.6 and 4<=c<=8 and len(m.faces)>400 and m.is_watertight"'
  ;;
shop-jingle)
  cask musescore "MuseScore 4"; ls -d /Applications/MuseScore*; xattr -dr com.apple.quarantine /Applications/MuseScore*.app
  show "Write a jingle for my coffee shop Kopi Joki in MuseScore: eight bars for piano, cheerful and a little jazzy, with chords in the left hand. Save it on my Desktop as jingle, then open it and play it."
  f=$(find ~/Desktop ~/Documents -name "jingle*.mscz" | head -1); cp ~/Desktop/jingle* evidence/; M=$(ls /Applications/MuseScore*.app/Contents/MacOS/mscore | head -1); pkill -x mscore; sleep 3
  "$M" -o /tmp/jingle.musicxml "$f" 2>/dev/null; "$M" -o evidence/jingle.mp3 "$f" 2>/dev/null; "$M" -r 200 -o evidence/jingle.png "$f" 2>/dev/null; cp /tmp/jingle.musicxml evidence/
  check "eight full bars, two hands, real chords" 'python3 -c "
import re; x=open(\"/tmp/jingle.musicxml\").read(); part=x.split(\"<part id\")[1]; bars=part.count(\"<measure\"); notes=len(re.findall(\"<pitch>\",part)); chords=part.count(\"<chord\"); left=part.count(\"<staff>2\")
print(\"MEASURED\",bars,\"bars\",notes,\"notes\",chords,\"in chords\",left,\"left hand\"); assert bars==8 and notes>=40 and chords>=8 and left>=8"'
  ;;
shop-app)
  show "Make me a Mac app for taking orders in my coffee shop Kopi Joki, in SwiftUI: a menu of eight drinks with prices, one click adds a drink, the order with its total on the right, and a button to finish it. Blue and yellow, and make it look good. Build it, open it, and put two lattes and an iced tea in the order."
  find ~ -name "*.swift" -newer /tmp/screen -not -path "*/.build/*" -not -path "*/Library/*" 2>/dev/null | head; mkdir -p evidence/code; find ~ -name "*.swift" -newer /tmp/screen -not -path "*/.build/*" -not -path "*/Library/*" -exec cp {} evidence/code/ \; 2>/dev/null
  check "it is written in SwiftUI and it runs" 'cat evidence/code/*.swift | grep -q SwiftUI && osascript -e "tell application \"System Events\" to get name of every process whose visible is true" | tee evidence/running.txt | grep -qiE "kopi|joki|order|kasir|pos"'
  check "the judge is satisfied" 'python3 scripts/judge.py 7 "$(cat evidence/sentence.txt)" "This is the screen at the end. Judge the app window: does it look like something a shop would use, and does the order hold two lattes and an iced tea with the right total?" evidence/final.png'
  ;;
esac
