# One picture of the whole screen. It counts in real pixels, whatever the display scale is.
param([string]$File)
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace Win -Name Api -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);'
[void][Win.Api]::SetProcessDPIAware()
$w = [Win.Api]::GetSystemMetrics(0); $h = [Win.Api]::GetSystemMetrics(1)
$picture = New-Object System.Drawing.Bitmap $w, $h
[System.Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $picture.Size)
$picture.Save($File)
