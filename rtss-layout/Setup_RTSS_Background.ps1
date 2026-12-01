$ErrorActionPreference = "Stop"

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Start-Process -FilePath "powershell.exe" -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`"" -Verb RunAs
    exit
}

$rtssDir = "C:\Program Files (x86)\RivaTuner Statistics Server"
$sourceOvl = Join-Path $PSScriptRoot "LLM_Monitor.ovl"

Get-Process -Name "DesktopOverlayHost","DesktopOverlayHost64","RTSSHooksLoader64","RTSS" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 900

Copy-Item $sourceOvl "$rtssDir\Plugins\Client\Overlays\LLM_Monitor.ovl" -Force
[System.IO.File]::WriteAllText("$rtssDir\Plugins\Client\OverlayEditor.cfg", "[Settings]`r`nLayout=LLM_Monitor.ovl`r`n", [System.Text.Encoding]::ASCII)

function Set-IniValue {
    param([string]$Path, [string]$Section, [string]$Key, [string]$Value)
    $lines = if (Test-Path $Path) { [System.IO.File]::ReadAllLines($Path) } else { @() }
    $out = New-Object System.Collections.Generic.List[string]
    $inSection = $false; $foundSection = $false; $written = $false
    foreach ($line in $lines) {
        if ($line -match '^\s*\[(.+)\]\s*$') {
            if ($inSection -and -not $written) { $out.Add("$Key=$Value"); $written = $true }
            $inSection = ($matches[1] -eq $Section)
            if ($inSection) { $foundSection = $true }
            $out.Add($line)
        } elseif ($inSection -and $line -match "^\s*$([regex]::Escape($Key))\s*=") {
            if (-not $written) { $out.Add("$Key=$Value"); $written = $true }
        } else {
            $out.Add($line)
        }
    }
    if ($inSection -and -not $written) { $out.Add("$Key=$Value") }
    if (-not $foundSection) { $out.Add("[$Section]"); $out.Add("$Key=$Value") }
    [System.IO.File]::WriteAllLines($Path, $out, [System.Text.Encoding]::ASCII)
}

$globalPath = "$rtssDir\Profiles\Global"
Set-IniValue $globalPath "OSD" "EnableOSD" "1"
Set-IniValue $globalPath "OSD" "EnableStat" "0"
Set-IniValue $globalPath "OSD" "PositionX" "-4"
Set-IniValue $globalPath "OSD" "PositionY" "4"
Set-IniValue $globalPath "OSD" "ZoomRatio" "2"
Set-IniValue $globalPath "OSD" "CoordinateSpace" "0"
foreach ($r in @("RendererDirect3D8","RendererDirect3D9","RendererDirect3D10","RendererDirect3D11","RendererDirect3D12","RendererOpenGL","RendererVulkan")) {
    Set-IniValue $globalPath $r "Implementation" "2"
}

$configPath = "$rtssDir\Profiles\Config"
Set-IniValue $configPath "Shared" "Flags" "00000001"
Set-IniValue $configPath "Plugins" "OverlayEditor.dll" "1"

Start-Process -FilePath "$rtssDir\RTSS.exe" -WorkingDirectory $rtssDir
Write-Host "RTSS updated and started in background mode (without DesktopOverlayHost)." -ForegroundColor Green
Start-Sleep -Seconds 2
