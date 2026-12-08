<#
.SYNOPSIS
  Saves a dump of every program that crashes during a CI job (Windows), for the job to upload.

.DESCRIPTION
  -Enable turns on Windows Error Reporting's local dumps for every program, into -Out. A test binary or the app that
  dies without a panic message (an access violation in a native library, a fast-fail) then leaves a mini dump.

  -Collect, run at the end of the job, prints each dump's crashing stack with cdb when the runner has a debugger, and
  copies the crashed program and its .pdb (from target\debug or target\debug\deps) next to the dump, so the
  hang-dumps / crash-dumps artifact can be opened with WinDbg.

.EXAMPLE
  pwsh -File tools/ci/crash-dumps.ps1 -Enable -Out crash-dumps
  pwsh -File tools/ci/crash-dumps.ps1 -Collect -Out crash-dumps
#>
param(
    [switch]$Enable,
    [switch]$Collect,
    [string]$Out = 'crash-dumps',
    [string]$Target = 'target'
)

$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path

if ($Enable) {
    $key = 'HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps'
    New-Item -Path $key -Force | Out-Null
    Set-ItemProperty -Path $key -Name DumpFolder -Value $Out -Type ExpandString
    # 1: a mini dump (the threads' stacks and the modules); full dumps of the test binaries would fill the disk.
    Set-ItemProperty -Path $key -Name DumpType -Value 1 -Type DWord
    Set-ItemProperty -Path $key -Name DumpCount -Value 50 -Type DWord
    # No "program has stopped working" dialog: on a runner nobody closes it, and the crashed program never exits.
    Set-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting' -Name DontShowUI -Value 1 -Type DWord
    Write-Host "crash dumps: Windows Error Reporting writes a dump of any crashed program to $Out"
    $dbg = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\Debuggers\x64\cdb.exe" -ErrorAction SilentlyContinue
    Write-Host "crash dumps: cdb $(if ($dbg) { "found at $($dbg.FullName)" } else { 'not installed: dumps only, no stacks in the log' })"
}

if ($Collect) {
    $dumps = @(Get-ChildItem -Path $Out -Filter *.dmp -ErrorAction SilentlyContinue)
    if ($dumps.Count -eq 0) {
        Write-Host 'crash dumps: no program crashed'
        exit 0
    }
    $root = if ([IO.Path]::IsPathRooted($Target)) { $Target } else { Join-Path (Get-Location) $Target }
    $cdb = @("${env:ProgramFiles(x86)}\Windows Kits\10\Debuggers\x64\cdb.exe", "$env:ProgramFiles\Windows Kits\10\Debuggers\x64\cdb.exe") |
        Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    foreach ($d in $dumps) {
        # WER names a dump <program>.exe.<pid>.dmp.
        $exe = ($d.Name -split '\.exe\.')[0]
        Write-Host "::error::$exe crashed; its dump is $($d.Name) in the crash-dumps artifact"
        foreach ($dir in @("$root\debug\deps", "$root\debug", "$root\release")) {
            foreach ($ext in @('exe', 'pdb')) {
                $f = Join-Path $dir "$exe.$ext"
                if (Test-Path $f) { Copy-Item $f $Out -Force }
            }
        }
        if ($cdb) {
            $sym = "srv*$Out\symbols*https://msdl.microsoft.com/download/symbols;$Out"
            Write-Host "::group::crash stack of $exe"
            $shown = $false
            & $cdb -z $d.FullName -y $sym -lines -c '.ecxr; kn 60; ~*kn 30; q' 2>&1 | ForEach-Object {
                $line = "$_"
                if ($shown -and $line -notmatch '^(NatVis|DBGHELP)') { Write-Host $line }
                if ($line -match 'Reading initial command') { $shown = $true }
            }
            Write-Host '::endgroup::'
        }
    }
}
