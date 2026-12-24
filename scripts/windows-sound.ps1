# A virtual cable for a Windows machine without any sound (CI): what goes into its speaker comes out of its
# microphone.
$ErrorActionPreference = 'Stop'
$to = Join-Path $env:TEMP 'cable'; New-Item -ItemType Directory -Force $to | Out-Null
Invoke-WebRequest 'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack43.zip' -OutFile "$to\cable.zip" -UseBasicParsing
Expand-Archive -Force "$to\cable.zip" $to
# Windows asks whether the maker of a driver is trusted, unless its certificate is known already.
$cat = Get-ChildItem $to -Filter '*.cat' | Select-Object -First 1
$maker = (Get-AuthenticodeSignature $cat.FullName).SignerCertificate
$store = New-Object Security.Cryptography.X509Certificates.X509Store 'TrustedPublisher', 'LocalMachine'
$store.Open('ReadWrite'); $store.Add($maker); $store.Close()
Start-Service Audiosrv
Start-Process -Wait "$to\VBCABLE_Setup_x64.exe" -ArgumentList '-i', '-h'
Start-Sleep 5
foreach ($place in 'HKLM', 'HKCU') {
  $key = "${place}:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone"
  foreach ($k in $key, "$key\NonPackaged") { New-Item -Force $k -ErrorAction SilentlyContinue | Out-Null; Set-ItemProperty $k Value Allow -ErrorAction SilentlyContinue }
}
Get-CimInstance Win32_SoundDevice | Select-Object Name, Status | Out-String
