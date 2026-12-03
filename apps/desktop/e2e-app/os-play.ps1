# Opens each file with Windows' own media pipeline (Windows.Media.Playback.MediaPlayer, the engine behind the
# Media Player app), plays it muted for about 2 s, and reports whether playback advanced, the duration and frame size.
# Run with Windows PowerShell 5.1 (WinRT projection): powershell -NoProfile -File osplay.ps1 <files...>
param([Parameter(ValueFromRemainingArguments = $true)][string[]]$Files)
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
$null = [Windows.Media.Core.MediaSource, Windows.Media.Core, ContentType = WindowsRuntime]
$null = [Windows.Media.Playback.MediaPlayer, Windows.Media.Playback, ContentType = WindowsRuntime]
$ext = [System.WindowsRuntimeSystemExtensions].GetMethods()
$asTaskOp = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
$asTaskAction = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' } | Select-Object -First 1
foreach ($f in $Files) {
    $name = Split-Path $f -Leaf
    try {
        $full = (Resolve-Path $f).Path
        $t = $asTaskOp.MakeGenericMethod([Windows.Storage.StorageFile]).Invoke($null, @([Windows.Storage.StorageFile]::GetFileFromPathAsync($full)))
        $file = $t.Result
        $src = [Windows.Media.Core.MediaSource]::CreateFromStorageFile($file)
        $open = $asTaskAction.Invoke($null, @($src.OpenAsync()))
        if (-not $open.Wait(15000)) { "${name}: TIMED OUT opening"; continue }
        $p = New-Object Windows.Media.Playback.MediaPlayer
        $p.IsMuted = $true
        $p.Source = $src
        $p.Play()
        $deadline = (Get-Date).AddSeconds(8)
        while ($p.PlaybackSession.Position.TotalSeconds -lt 1.0 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
        $s = $p.PlaybackSession
        $verdict = if ($s.Position.TotalSeconds -lt 1.0) { "DID NOT ADVANCE (state $($s.PlaybackState))" }
            elseif ($s.NaturalVideoWidth -eq 0) { 'PLAYS WITHOUT PICTURE (no Windows decoder for the video, or no video)' }
            else { 'PLAYS' }
        "{0}: {1} (duration {2:N2} s, {3}x{4}, played to {5:N2} s)" -f $name, $verdict, $s.NaturalDuration.TotalSeconds, $s.NaturalVideoWidth, $s.NaturalVideoHeight, $s.Position.TotalSeconds
        $p.Dispose()
    } catch {
        $e = $_.Exception
        while ($e.InnerException) { $e = $e.InnerException }
        "{0}: FAILED ({1})" -f $name, $e.Message.Trim()
    }
}
