<#
.SYNOPSIS
  Stops test binaries that run for too long, and records why they were stuck.

.DESCRIPTION
  CI starts this script in the background before `cargo test` and stops it afterwards. Every 15 seconds it looks for
  processes whose program is in target\debug\deps or target\release\deps (the test binaries). When one has run for more
  than -Minutes, the script:
    1. writes an ::error:: line with the binary name;
    2. prints the stack of every thread with cdb, if a debugger is installed (Rust names each test thread after its
       test, so the stacks name the stuck test);
    3. writes a full memory dump and the binary's .pdb to -Out, for the job to upload;
    4. stops the process, so that `cargo test --no-fail-fast` goes on with the next binary and the step fails.

  Without this, a stuck test holds the job until the 6-hour job limit.

.EXAMPLE
  pwsh -File tools/ci/hang-watchdog.ps1 -Minutes 12 -Out hang-dumps
#>
param(
    [double]$Minutes = 12,
    [string]$Out = 'hang-dumps',
    [string]$Target = 'target'
)

$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$root = if ([IO.Path]::IsPathRooted($Target)) { $Target } else { Join-Path (Get-Location) $Target }
$depsDirs = @('debug', 'release') | ForEach-Object { Join-Path $root "$_\deps" }

function Find-Cdb {
    $candidates = @(
        "${env:ProgramFiles(x86)}\Windows Kits\10\Debuggers\x64\cdb.exe",
        "$env:ProgramFiles\Windows Kits\10\Debuggers\x64\cdb.exe"
    )
    foreach ($c in $candidates) { if ($c -and (Test-Path $c)) { return $c } }
    $cmd = Get-Command cdb.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

function Get-Procdump {
    $exe = Join-Path $Out 'procdump\procdump64.exe'
    if (Test-Path $exe) { return $exe }
    try {
        $zip = Join-Path $Out 'procdump.zip'
        Invoke-WebRequest -UseBasicParsing -Uri 'https://download.sysinternals.com/files/Procdump.zip' -OutFile $zip
        Expand-Archive -Force -Path $zip -DestinationPath (Join-Path $Out 'procdump')
        Remove-Item $zip -Force
        return $exe
    } catch {
        Write-Host "hang-watchdog: could not download procdump: $_"
        return $null
    }
}

function Stop-Stuck([System.Diagnostics.Process]$p) {
    $name = $p.ProcessName
    $ran = [math]::Round(((Get-Date) - $p.StartTime).TotalMinutes, 1)
    Write-Host "::error::$name (pid $($p.Id)) ran for $ran minutes, more than the $Minutes-minute limit: a test in it is stuck. Its thread stacks follow; the dump is in the hang-dumps artifact."
    $cdb = Find-Cdb
    $sym = "srv*$Out\symbols*https://msdl.microsoft.com/download/symbols;$(Split-Path $p.Path)"
    if ($cdb) {
        Write-Host "::group::thread stacks of $name"
        # -pv: look without stopping or changing the process.
        # Only what follows the command echo: the debugger's banner and symbol-path notes are left out.
        $shown = $false
        & $cdb -pv -p $p.Id -y $sym -lines -c '.reload; ~*k 60; q' 2>&1 | ForEach-Object {
            $line = "$_"
            if ($shown -and $line -notmatch '^(NatVis|DBGHELP)') { Write-Host $line }
            if ($line -match 'Reading initial command') { $shown = $true }
        }
        Write-Host '::endgroup::'
    } else {
        Write-Host 'hang-watchdog: no cdb on this runner; only the dump is saved.'
    }
    $procdump = Get-Procdump
    if ($procdump) {
        & $procdump -accepteula -ma $p.Id (Join-Path $Out "$name.dmp") 2>&1 | Select-Object -Last 2 | ForEach-Object { Write-Host $_ }
        $pdb = [IO.Path]::ChangeExtension($p.Path, 'pdb')
        if (Test-Path $pdb) { Copy-Item $pdb $Out -Force }
        Copy-Item $p.Path $Out -Force
    }
    Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
}

Write-Host "hang-watchdog: test binaries running longer than $Minutes minutes are stopped (dumps to $Out)"
while ($true) {
    Get-Process -ErrorAction SilentlyContinue | Where-Object {
        # Path and StartTime are empty for processes this account cannot open, and for one that has just exited.
        $path = $_.Path
        $started = $_.StartTime
        $path -and $started -and
            ($depsDirs | Where-Object { $path.StartsWith($_, [StringComparison]::OrdinalIgnoreCase) }) -and
            ((Get-Date) - $started).TotalMinutes -ge $Minutes
    } | ForEach-Object {
        try { Stop-Stuck $_ } catch { Write-Host "hang-watchdog: $_" }
    }
    Start-Sleep -Seconds 15
}
