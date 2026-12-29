# Installs the setup in dist without its pages, looks at what is there, and removes it again.
# For the build on GitHub: it would take your own installed copy away.
$ErrorActionPreference = 'Stop'
$app = "$env:LOCALAPPDATA\Programs\creative-island"
$list = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{7C1F0B52-6A0E-4D0B-9C57-2E3B8B1D4A90}_is1'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\creative-island.lnk"

function Check($what, $good) { if (-not $good) { throw "Not so: $what" }; "ok: $what" }
function Start-Setup($file, $more) {
    $p = Start-Process $file -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') + $more) -PassThru
    if (-not $p.WaitForExit(180000)) { throw "$file does not end" }
    Check "$(Split-Path $file -Leaf) ends well ($($p.ExitCode))" ($p.ExitCode -eq 0)
}

$setup = (Get-ChildItem dist\*-windows-setup.exe).FullName
Start-Setup $setup @('/TASKS=login', "/LOG=$env:RUNNER_TEMP\setup.log")
Check 'the program is there' (Test-Path "$app\creative-island.exe")
Check 'the Start menu has it' (Test-Path $menu)
Check 'it starts at login' ((Get-ItemProperty $run).'creative-island' -eq "`"$app\creative-island.exe`"")
$entry = Get-ItemProperty $list
Check "Windows lists it: $($entry.DisplayName) $($entry.DisplayVersion)" ($entry.DisplayName -eq 'creative-island')
Check 'the folder is where the app looks for it' ($entry.InstallLocation.TrimEnd('\') -eq $app)
Check 'the program has an icon and a version' ((Get-Item "$app\creative-island.exe").VersionInfo.ProductVersion -like "$($entry.DisplayVersion)*")
# (a new Windows does not have these: .cargo/config.toml puts them into the program)
$inside = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$app\creative-island.exe"))
Check 'it needs no Visual C++ files' ($inside -notmatch '(?i)(vcruntime|msvcp)\d+\w*\.dll')
Get-ChildItem $app | Format-Table Name, Length

# once more over it, as for a new version
Start-Setup $setup @()

New-Item -ItemType Directory -Force "$env:APPDATA\creative-island" | Out-Null
Start-Setup "$app\unins000.exe" @()
# (the uninstaller goes on in a copy of itself)
for ($i = 0; (Test-Path $app) -and $i -lt 60; $i++) { Start-Sleep 1 }
Check 'the program is gone' (-not (Test-Path "$app\creative-island.exe"))
Check 'the Start menu has it no more' (-not (Test-Path $menu))
Check 'Windows lists it no more' (-not (Test-Path $list))
Check 'nor does it start at login' (-not (Get-ItemProperty $run).'creative-island')
Check 'what someone saved is still there' (Test-Path "$env:APPDATA\creative-island")
