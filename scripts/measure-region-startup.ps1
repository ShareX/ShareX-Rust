# Measures Region Capture startup on Windows with SHAREX_PROFILE_STARTUP=1, in a sandboxed ShareX (`-sandbox`, which
# saves nothing). Each run starts a Rectangle region capture, waits for the overlay, closes it with Escape and repeats.
# Prints each step's median, min and max in ms after the command arrived.
#
#   pwsh scripts/measure-region-startup.ps1 [-Runs 10] [-Cold] [-Exe target/release/sharex.exe]
#   pwsh scripts/measure-region-startup.ps1 -Compare [-Runs 10] [-Cold]
#
# Warm (the default): one ShareX keeps running and each run sends it `-RectangleRegion`, as a second launch or a key
# binding does; the hotkey path is the same from "command received" on. Cold (`-Cold`): each run is a new
# `sharex -RectangleRegion` with no ShareX running, and "process started" shows how long before the command the
# process began (a negative time).
#
# `-Compare` measures the debug and the release build (`target/debug`, `target/release`; build both first) and prints
# their medians side by side. `-Exe` takes several executables to compare others.
#
# Only the ShareX processes this script starts are stopped; a ShareX already running elsewhere is left alone.
param(
    [int]$Runs = 10,
    [switch]$Cold,
    [switch]$Compare,
    [string[]]$Exe = @("target/release/sharex.exe"),
    [int]$SettleMs = 1500
)
$ErrorActionPreference = "Stop"
if ($Compare) { $Exe = @("target/debug/sharex.exe", "target/release/sharex.exe") }
$env:SHAREX_PROFILE_STARTUP = "1"
$env:RUST_LOG = "info"
$shell = New-Object -ComObject WScript.Shell

# Runs the captures with one executable and returns its runs, each an ordered step -> ms map.
function Measure-Build([string]$ExePath, [string]$Log) {
    $start = {
        param([string[]]$ArgList, [int]$Index)
        Start-Process -FilePath $ExePath -ArgumentList $ArgList -PassThru -RedirectStandardError "$Log.$Index" -RedirectStandardOutput "$Log.$Index.out"
    }
    $close = {
        Start-Sleep -Milliseconds $SettleMs
        $null = $shell.SendKeys("{ESC}")
        Start-Sleep -Milliseconds 700
    }
    $started = @()
    try {
        if ($Cold) {
            for ($i = 0; $i -lt $Runs; $i++) {
                $app = & $start @("-sandbox", "-silent", "-RectangleRegion") $i
                $started += $app
                Start-Sleep -Milliseconds 1000
                & $close
                if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force; $app.WaitForExit() }
            }
        } else {
            $app = & $start @("-sandbox", "-silent") 0
            $started += $app
            Start-Sleep -Milliseconds 3000
            if ($app.HasExited) { throw "ShareX exited at startup; see $Log.0" }
            for ($i = 0; $i -lt $Runs; $i++) {
                $null = Start-Process -FilePath $ExePath -ArgumentList "-sandbox", "-RectangleRegion" -PassThru -Wait
                & $close
            }
        }
    } finally {
        foreach ($p in $started) { if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; $p.WaitForExit() } }
    }
    Get-ChildItem "$Log.*" -Exclude "*.out" | Sort-Object { [int]($_.Name -replace '.*\.', '') } | Get-Content | Set-Content $Log
    Remove-Item "$Log.*"

    # One run per "command ... received"; the steps after it until the next one ("process started" comes just before it).
    $runsSeen = @()
    $current = $null
    $process = $null
    foreach ($line in Get-Content $Log) {
        if ($line -match 'startup:\s+(-?[\d.]+) ms (.+)$') {
            $ms = [double]$Matches[1]; $step = $Matches[2].Trim()
            if ($step -eq "process started") { $process = $ms; continue }
            if ($step -like "command -*received") {
                $current = [ordered]@{}
                # Warm, the first command only shows how long the script waited after starting ShareX.
                if ($Cold -and $null -ne $process) { $current["process started"] = $process }
                $process = $null
                $runsSeen += , $current
                continue
            }
            if ($null -ne $current -and -not $current.Contains($step)) { $current[$step] = $ms }
        }
    }
    if ($runsSeen.Count -eq 0) { throw "no startup lines in $Log" }
    , $runsSeen
}

function Get-Stats($RunsSeen, [string]$Step) {
    $v = @($RunsSeen | Where-Object { $_.Contains($Step) } | ForEach-Object { $_[$Step] } | Sort-Object)
    if ($v.Count -eq 0) { return $null }
    $median = if ($v.Count % 2) { $v[[int][math]::Floor($v.Count / 2)] } else { ($v[$v.Count / 2 - 1] + $v[$v.Count / 2]) / 2 }
    [pscustomobject]@{ Median = $median; Min = $v[0]; Max = $v[-1] }
}

$builds = [ordered]@{}
foreach ($path in $Exe) {
    $exePath = (Resolve-Path $path).Path
    $name = Split-Path (Split-Path $exePath -Parent) -Leaf
    if ($builds.Contains($name)) { $name = $exePath }
    $log = Join-Path ([IO.Path]::GetTempPath()) ("sharex-region-startup-$PID-" + ($name -replace '[^\w]', '_') + ".log")
    $runsSeen = Measure-Build $exePath $log
    $builds[$name] = [pscustomobject]@{ Runs = $runsSeen; Log = $log }
}

# Steps in the order the most complete run logged them.
$order = [System.Collections.Generic.List[string]]::new()
foreach ($b in $builds.Values) {
    foreach ($step in ($b.Runs | Sort-Object { $_.Count } -Descending | Select-Object -First 1).Keys) {
        if (-not $order.Contains($step)) { $order.Add($step) }
    }
}
$mode = if ($Cold) { "cold" } else { "warm" }

if ($builds.Count -eq 1) {
    $b = @($builds.Values)[0]
    "{0} {1} runs ({2} logged)" -f $Runs, $mode, $b.Runs.Count
    "{0,-48} {1,9} {2,9} {3,9}" -f "step", "median", "min", "max"
    foreach ($step in $order) {
        $s = Get-Stats $b.Runs $step
        if ($s) { "{0,-48} {1,9:N1} {2,9:N1} {3,9:N1}" -f $step, $s.Median, $s.Min, $s.Max }
    }
} else {
    $names = @($builds.Keys)
    "{0} {1} runs per build, medians in ms ({2})" -f $Runs, $mode, (($names | ForEach-Object { "$_ $($builds[$_].Runs.Count) logged" }) -join ", ")
    $header = "{0,-40}" -f "step"
    foreach ($n in $names) { $header += " {0,10}" -f $n }
    $header += " {0,8}" -f "ratio"
    $header
    foreach ($step in $order) {
        $row = "{0,-40}" -f $step
        $medians = @()
        foreach ($n in $names) {
            $s = Get-Stats $builds[$n].Runs $step
            $medians += if ($s) { $s.Median } else { $null }
            $row += if ($s) { " {0,10:N1}" -f $s.Median } else { " {0,10}" -f "-" }
        }
        # The first build against the last (debug / release with -Compare).
        $ratio = if ($null -ne $medians[0] -and $medians[-1] -and $medians[-1] -ne 0) { "{0:N1}x" -f ($medians[0] / $medians[-1]) } else { "" }
        $row += " {0,8}" -f $ratio
        $row
    }
}
foreach ($n in $builds.Keys) { "log ($n): $($builds[$n].Log)" }
