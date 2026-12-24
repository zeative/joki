# Gives the main display that size, in pixels: windows-size.ps1 <width> <height>
param([int]$Width = 1600, [int]$Height = 900)
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Size {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Mode {
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Device; public short Version, Driver, Size, Extra; public int Fields;
    public int X, Y, Turned, Output; public short Color, Duplex, YRes, TrueType, Collate; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Form;
    public short LogPixels; public int Bits, Width, Height, Flags, Rate, A, B, C, D, E, F, G, H; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettings(string device, int n, ref Mode m);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettings(ref Mode m, int flags);
  public static string To(int w, int h) {
    var m = new Mode(); m.Size = (short)Marshal.SizeOf(m); EnumDisplaySettings(null, -1, ref m);
    string was = m.Width + "x" + m.Height; m.Width = w; m.Height = h; m.Fields = 0x180000;
    return was + " to " + w + "x" + h + ": " + ChangeDisplaySettings(ref m, 1); // 0 means that it worked
  }
}
'@
[Size]::To($Width, $Height)
