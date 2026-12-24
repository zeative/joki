# Runs inside the shell fence and talks to the LibreOffice that is open. Called with a file: the name of the
# connection on its first line, then what to do on the second, and what comes with that below.
import io, json, sys, traceback
import uno

with open(sys.argv[1], encoding="utf-8") as f:
    where, job, rest = f.readline().strip(), f.readline().strip(), f.read()


def connect():
    here = uno.getComponentContext()
    find = here.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", here)
    there = find.resolve(f"uno:pipe,name={where};urp;StarOffice.ComponentContext")
    return there.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", there)


desktop = connect()
doc = desktop.getCurrentComponent()
is_sheet = doc is not None and doc.supportsService("com.sun.star.sheet.SpreadsheetDocument")


def cells(text):
    """`A1:C5`, `Sheet2!A1`, `C:C`, or everything that has content."""
    if not is_sheet:
        raise SystemExit("no spreadsheet is in front. Open it first, or use `read`")
    sheet = doc.CurrentController.ActiveSheet
    name, mark, text = text.strip().rpartition("!")
    if mark:
        name = name.strip("'")
        if not doc.Sheets.hasByName(name):
            raise SystemExit(f"there is no sheet {name!r}, there is: {', '.join(doc.Sheets.ElementNames)}")
        sheet = doc.Sheets.getByName(name)
        doc.CurrentController.setActiveSheet(sheet)
    used = sheet.createCursor()
    used.gotoEndOfUsedArea(False)
    end = used.RangeAddress
    if not text.strip():
        return sheet.getCellRangeByPosition(0, 0, end.EndColumn, end.EndRow)
    try:
        area = sheet.getCellRangeByName(text.replace("$", ""))
    except Exception:
        raise SystemExit(f"{text!r} is not a range of cells")
    a = area.RangeAddress
    if a.EndRow - a.StartRow > 100000 or a.EndColumn - a.StartColumn > 1000:
        # A whole column or row goes on for a million empty cells.
        last = max(a.StartColumn, min(a.EndColumn, end.EndColumn)), max(a.StartRow, min(a.EndRow, end.EndRow))
        area = sheet.getCellRangeByPosition(a.StartColumn, a.StartRow, *last)
    return area


def shown(area):
    a = area.RangeAddress
    wide, tall = a.EndColumn - a.StartColumn + 1, a.EndRow - a.StartRow + 1
    if wide * tall > 20000:
        return [[str(v) for v in row] for row in area.getDataArray()]
    return [[area.getCellByPosition(x, y).String for x in range(wide)] for y in range(tall)]


def put(cell, text):
    if not text.startswith("="):
        # As if it was typed, so a date becomes a date.
        cell.FormulaLocal = text
        return
    cell.Formula = text
    if cell.getError() and "," in text:
        # Inside, LibreOffice separates with a semicolon.
        parts = text.split('"')
        parts[::2] = [p.replace(",", ";") for p in parts[::2]]
        cell.Formula = '"'.join(parts)


def once(work):
    """The user can take it back in one step."""
    undo = doc.UndoManager if doc is not None and hasattr(doc, "UndoManager") else None
    if undo is None:
        return work()
    undo.enterUndoContext("Joki")
    try:
        return work()
    finally:
        undo.leaveUndoContext()


def read():
    area = cells(rest)
    a = area.RangeAddress
    print(json.dumps({"start": [a.StartColumn + 1, a.StartRow + 1], "rows": shown(area)}))


def write():
    ask = json.loads(rest)
    first = cells(ask["start"]).RangeAddress
    sheet = doc.CurrentController.ActiveSheet
    rows = ask["rows"]
    wide = max(map(len, rows))
    area = sheet.getCellRangeByPosition(
        first.StartColumn, first.StartRow, first.StartColumn + wide - 1, first.StartRow + len(rows) - 1)

    def fill():
        for y, row in enumerate(rows):
            for x, text in enumerate(row):
                put(area.getCellByPosition(x, y), text)

    once(fill)
    doc.CurrentController.select(area)
    print(json.dumps({"rows": shown(area)}))


def run():
    out = io.StringIO()
    box = {"uno": uno, "desktop": desktop, "doc": doc, "result": None}
    old, sys.stdout = sys.stdout, out
    try:
        once(lambda: exec(compile(rest, "<joki>", "exec"), box))
    except BaseException:
        sys.stdout = old
        print(out.getvalue()[-4000:], end="")
        kind, value, at = sys.exc_info()
        while at and at.tb_frame.f_code.co_filename != "<joki>":
            at = at.tb_next
        sys.exit("".join(traceback.format_exception(kind, value, at))[-3000:])
    sys.stdout = old
    print(out.getvalue()[-8000:], end="")
    if box["result"] is not None:
        print(box["result"])


{"read": read, "write": write, "run": run}[job]()
