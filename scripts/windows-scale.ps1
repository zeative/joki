# Sets how large Windows shows everything on the main display, as in Settings > Display > Scale. Laptops
# mostly use 125 or 150.
#   windows-scale.ps1 <percent>
param([int]$Percent = 150)
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Scale {
  [StructLayout(LayoutKind.Sequential)] struct Luid { public uint Low; public int High; }
  [StructLayout(LayoutKind.Sequential)] struct Source { public Luid Adapter; public uint Id, Mode, Status; }
  [StructLayout(LayoutKind.Sequential)] struct Target { public Luid Adapter; public uint Id, Mode, Technology, Rotation, Scaling, RateUp, RateDown, Lines; public int Available; public uint Status; }
  [StructLayout(LayoutKind.Sequential)] struct Path { public Source Source; public Target Target; public uint Flags; }
  [StructLayout(LayoutKind.Sequential)] struct Mode { [MarshalAs(UnmanagedType.ByValArray, SizeConst = 64)] public byte[] All; }
  [StructLayout(LayoutKind.Sequential)] struct Head { public int Type, Size; public Luid Adapter; public uint Id; }
  [StructLayout(LayoutKind.Sequential)] struct Get { public Head Head; public int Least, Now, Most; }
  [StructLayout(LayoutKind.Sequential)] struct Set { public Head Head; public int Steps; }
  [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint what, out uint paths, out uint modes);
  [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint what, ref uint paths, [Out] Path[] p, ref uint modes, [Out] Mode[] m, IntPtr none);
  [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref Get g);
  [DllImport("user32.dll")] static extern int DisplayConfigSetDeviceInfo(ref Set s);
  static readonly int[] Steps = { 100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500 };
  public static string To(int percent) {
    uint n, m; GetDisplayConfigBufferSizes(2, out n, out m);
    var paths = new Path[n]; var modes = new Mode[m]; QueryDisplayConfig(2, ref n, paths, ref m, modes, IntPtr.Zero);
    var get = new Get(); get.Head.Type = -3; get.Head.Size = Marshal.SizeOf(get); get.Head.Adapter = paths[0].Source.Adapter; get.Head.Id = paths[0].Source.Id;
    int read = DisplayConfigGetDeviceInfo(ref get), usual = -get.Least;
    var set = new Set(); set.Head = get.Head; set.Head.Type = -4; set.Head.Size = Marshal.SizeOf(set); set.Steps = Array.IndexOf(Steps, percent) - usual;
    return "read " + read + ", usual " + Steps[usual] + ", now " + Steps[usual + get.Now] + ", set " + DisplayConfigSetDeviceInfo(ref set);
  }
}
'@
[Scale]::To($Percent)
