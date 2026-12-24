// The Windows version of `tools.m`: a place to try Joki's general tools. Open and Save windows, files dropped
// onto a window, a field that rejects pasting, and keys that must not get stuck. Everything received is
// written to a file.
//   tools.exe <note file>
using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Windows.Forms;

static class Tools
{
    static string file;
    static readonly Dictionary<string, string> got = new Dictionary<string, string>();

    static string Text(string s) { return "\"" + s.Replace("\\", "\\\\").Replace("\"", "\\\"") + "\""; }
    static string List(string[] all) { return "[" + string.Join(",", all.Select(Text)) + "]"; }
    static void Put(string key, string json)
    {
        got[key] = json;
        File.WriteAllText(file + ".half", "{" + string.Join(",", got.Select(g => Text(g.Key) + ":" + g.Value)) + "}");
        File.Delete(file);
        File.Move(file + ".half", file);
    }

    /// Draws its own text, so nothing outside can read it, and does not know Ctrl+V.
    class OpaqueField : Control
    {
        string text = "";
        public OpaqueField() { SetStyle(ControlStyles.Selectable | ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint, true); TabStop = true; }
        static int Held(Keys k) { return (int)(k & Keys.Modifiers) >> 16; }
        protected override void OnMouseDown(MouseEventArgs e) { Focus(); Put("click", Held(ModifierKeys).ToString()); }
        protected override bool IsInputKey(Keys k) { return true; }
        protected override void OnKeyDown(KeyEventArgs e) { Put("held", Held(ModifierKeys).ToString()); }
        protected override void OnKeyUp(KeyEventArgs e) { Put("held", Held(ModifierKeys).ToString()); }
        protected override void OnKeyPress(KeyPressEventArgs e)
        {
            if (char.IsControl(e.KeyChar)) return;
            text += e.KeyChar; Put("typed", Text(text)); Invalidate();
        }
        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.Clear(Color.FromArgb(31, 31, 31));
            using (var font = new Font("Segoe UI", 16)) e.Graphics.DrawString(text, font, Brushes.White, 16, 16);
        }
    }

    [STAThread]
    static void Main(string[] args)
    {
        file = args[0];
        Application.EnableVisualStyles();
        var form = new Form { Text = "Tools", ClientSize = new Size(860, 560), StartPosition = FormStartPosition.Manual, Location = new Point(80, 80) };
        var import = new Button { Text = "Import", Bounds = new Rectangle(20, 20, 120, 32) };
        var save = new Button { Text = "Save as", Bounds = new Rectangle(160, 20, 160, 32) };
        import.Click += (_, __) =>
        {
            using (var d = new OpenFileDialog { Multiselect = true })
                Put("opened", List(d.ShowDialog(form) == DialogResult.OK ? d.FileNames : new string[0]));
        };
        save.Click += (_, __) =>
        {
            using (var d = new SaveFileDialog { FileName = "untitled" })
                Put("saved", Text(d.ShowDialog(form) == DialogResult.OK ? d.FileName : ""));
        };
        var zone = new Panel { Bounds = new Rectangle(20, 70, 820, 230), BackColor = Color.FromArgb(217, 230, 255), AllowDrop = true };
        zone.DragEnter += (_, e) => e.Effect = DragDropEffects.Copy;
        zone.DragDrop += (_, e) => Put("dropped", List((string[])e.Data.GetData(DataFormats.FileDrop) ?? new string[0]));
        form.Controls.AddRange(new Control[] { import, save, zone, new OpaqueField { Bounds = new Rectangle(20, 320, 820, 220) } });
        form.Shown += (_, __) => form.Activate();
        Application.Run(form);
    }
}
