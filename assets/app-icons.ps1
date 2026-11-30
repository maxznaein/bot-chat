# Saves the icon Windows shows for each Start menu app as a PNG, for Bot
# Chat's Connect Apps window. Usage: app-icons.ps1 <output folder>
# Each file is named after the app (letters, digits and dashes). Nothing is
# sent anywhere; this only reads icons already on this PC.
param([string]$Out)
$ErrorActionPreference = 'Stop'
if (-not $Out) { exit 2 }
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @'
using System; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public static class AppIcon {
  [StructLayout(LayoutKind.Sequential)] public struct SIZE { public int cx, cy; }
  [StructLayout(LayoutKind.Sequential)] public struct BITMAP { public int bmType, bmWidth, bmHeight, bmWidthBytes; public ushort bmPlanes, bmBitsPixel; public IntPtr bmBits; }
  [ComImport, Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
  public interface IShellItemImageFactory { [PreserveSig] int GetImage(SIZE size, int flags, out IntPtr phbm); }
  [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
  static extern void SHCreateItemFromParsingName(string path, IntPtr pbc, [MarshalAs(UnmanagedType.LPStruct)] Guid riid, [MarshalAs(UnmanagedType.Interface)] out IShellItemImageFactory item);
  [DllImport("gdi32.dll")] static extern int GetObject(IntPtr h, int c, out BITMAP b);
  [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr h);
  public static bool Save(string appId, string file, int px) {
    IShellItemImageFactory f; IntPtr hbm = IntPtr.Zero;
    try {
      SHCreateItemFromParsingName("shell:AppsFolder\\" + appId, IntPtr.Zero, new Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), out f);
      SIZE s; s.cx = px; s.cy = px;
      if (f.GetImage(s, 0, out hbm) != 0 || hbm == IntPtr.Zero) return false;
      BITMAP b; GetObject(hbm, Marshal.SizeOf(typeof(BITMAP)), out b);
      if (b.bmBits == IntPtr.Zero || b.bmBitsPixel != 32) { using (var plain = Image.FromHbitmap(hbm)) plain.Save(file, ImageFormat.Png); return true; }
      // The pixels keep their see-through parts only when read directly.
      using (var raw = new Bitmap(b.bmWidth, b.bmHeight, b.bmWidthBytes, PixelFormat.Format32bppPArgb, b.bmBits))
      using (var copy = new Bitmap(b.bmWidth, b.bmHeight, PixelFormat.Format32bppArgb)) {
        using (var g = Graphics.FromImage(copy)) g.DrawImage(raw, 0, 0, b.bmWidth, b.bmHeight);
        copy.RotateFlip(RotateFlipType.RotateNoneFlipY);
        copy.Save(file, ImageFormat.Png);
      }
      return true;
    } catch { return false; } finally { if (hbm != IntPtr.Zero) DeleteObject(hbm); }
  }
}
'@
$n = 0
foreach ($a in Get-StartApps) {
  $name = (($a.Name.ToLower() -replace '[^a-z0-9]+', '-').Trim('-'))
  if (-not $name) { continue }
  $file = Join-Path $Out "$name.png"
  if (Test-Path $file) { continue }
  if ([AppIcon]::Save($a.AppID, $file, 96)) { $n++ }
}
"saved $n"
