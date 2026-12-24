# Nothing inside the fence may know what is in C:\ and C:\Users. The commands below look at every folder above
# a file before they touch it, and give up at those two. These take their place, and do the same without looking
# up. For the same reason a folder to work in becomes a drive of its own.
function global:Joki-Paths($Path, $LiteralPath) {
  foreach ($p in @($LiteralPath)) { if ($p) { $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($p) } }
  foreach ($p in @($Path)) {
    if (-not $p) { continue }
    $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($p)
    if ($full -notmatch '[*?]') { $full; continue }
    $found = [IO.Directory]::GetFileSystemEntries([IO.Path]::GetDirectoryName($full), [IO.Path]::GetFileName($full))
    if ($found) { $found }
  }
}
function global:Joki-Missing($Cmdlet, $Path) {
  $Cmdlet.WriteError((New-Object Management.Automation.ErrorRecord (New-Object IO.FileNotFoundException "Cannot find path '$Path' because it does not exist."), 'PathNotFound', 'ObjectNotFound', $Path))
}
function global:Set-Location {
  [CmdletBinding()] param([Parameter(Position = 0, ValueFromPipeline)][string]$Path = $HOME, [Alias('PSPath')][string]$LiteralPath, [switch]$PassThru)
  process {
    $to = Joki-Paths $(if (-not $LiteralPath) { $Path }) $LiteralPath | Select-Object -First 1
    if (-not [IO.Directory]::Exists($to)) { Joki-Missing $PSCmdlet $to; return }
    $global:JokiDrive++
    New-PSDrive -Name "Joki$global:JokiDrive" -PSProvider FileSystem -Root $to -Scope Global | Out-Null
    Microsoft.PowerShell.Management\Set-Location "Joki$($global:JokiDrive):\"
    [Environment]::CurrentDirectory = $to
  }
}
function global:Remove-Item {
  [CmdletBinding()] param([Parameter(Position = 0, ValueFromPipeline)][string[]]$Path, [Parameter(ValueFromPipelineByPropertyName)][Alias('PSPath')][string[]]$LiteralPath, [switch]$Recurse, [switch]$Force)
  process {
    foreach ($p in Joki-Paths $(if (-not $LiteralPath) { $Path }) $LiteralPath) {
      if ([IO.File]::Exists($p)) {
        if ($Force) { [IO.File]::SetAttributes($p, 'Normal') }
        [IO.File]::Delete($p)
      } elseif ([IO.Directory]::Exists($p)) { [IO.Directory]::Delete($p, [bool]$Recurse) } else { Joki-Missing $PSCmdlet $p }
    }
  }
}
function global:Move-Item {
  [CmdletBinding()] param([Parameter(Position = 0, ValueFromPipeline)][string[]]$Path, [Parameter(Position = 1)][string]$Destination = '.', [Parameter(ValueFromPipelineByPropertyName)][Alias('PSPath')][string[]]$LiteralPath, [switch]$Force, [switch]$PassThru)
  process {
    $goal = Joki-Paths $null $Destination
    foreach ($p in Joki-Paths $(if (-not $LiteralPath) { $Path }) $LiteralPath) {
      $to = if ([IO.Directory]::Exists($goal)) { [IO.Path]::Combine($goal, [IO.Path]::GetFileName($p)) } else { $goal }
      if ($Force -and $to -ne $p -and [IO.File]::Exists($to)) { [IO.File]::Delete($to) }
      if ([IO.File]::Exists($p)) { [IO.File]::Move($p, $to) } elseif ([IO.Directory]::Exists($p)) { [IO.Directory]::Move($p, $to) } else { Joki-Missing $PSCmdlet $p; continue }
      if ($PassThru) { Get-Item -LiteralPath $to }
    }
  }
}
function global:Rename-Item {
  [CmdletBinding()] param([Parameter(Position = 0, ValueFromPipeline)][string]$Path, [Parameter(Position = 1, ValueFromPipelineByPropertyName)][string]$NewName, [Parameter(ValueFromPipelineByPropertyName)][Alias('PSPath')][string]$LiteralPath, [switch]$Force, [switch]$PassThru)
  process {
    foreach ($p in Joki-Paths $(if (-not $LiteralPath) { $Path }) $LiteralPath) {
      Move-Item -LiteralPath $p -Destination ([IO.Path]::Combine([IO.Path]::GetDirectoryName($p), [IO.Path]::GetFileName($NewName))) -Force:$Force -PassThru:$PassThru
    }
  }
}
$global:JokiDrive = 0
Set-Location -LiteralPath ([Environment]::CurrentDirectory)
