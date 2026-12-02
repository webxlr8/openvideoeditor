# Builds the speaker-detection fixtures (add-speakers-and-caption-tools tasks 1.2 and 1.3) with the speech voices
# built into Windows (System.Speech). Nothing is downloaded; the media are not committed.
#
#   powershell -NoProfile -File tools/speaker-fixture/make-fixture.ps1 -Out <folder>
#
# Writes, as 16 kHz mono 16-bit WAV with a reference JSON next to each (one entry per sentence: where the voice is
# audible, and who speaks):
#   two-speakers.wav  about 10 minutes, two voices taking turns of one to four sentences (the DER fixture);
#   file-a.wav        voices A and B;   file-b.wav  voices A and C;   file-c.wav  voice A alone (the cross-file set).
# Voices: A = Microsoft David, B = Microsoft Zira, C = Microsoft Hazel. The sentences come from a seeded generator, so
# every run writes the same text; the audio depends on the voices installed.
param([Parameter(Mandatory = $true)][string]$Out)

Add-Type -AssemblyName System.Speech
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $Out | Out-Null

$voices = @{ A = 'Microsoft David Desktop'; B = 'Microsoft Zira Desktop'; C = 'Microsoft Hazel Desktop' }
$format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)

$subjects = @('The team', 'Our editor', 'A good story', 'The camera', 'This project', 'The audience', 'Every interview', 'The first cut', 'Our producer', 'The sound engineer', 'A short film', 'The last scene')
$verbs = @('needs', 'deserves', 'keeps', 'finds', 'shows', 'changes', 'brings', 'wants', 'misses', 'follows')
$objects = @('more time in the edit', 'a clear beginning', 'better light in the morning', 'the right music', 'a quiet room', 'honest answers', 'a strong ending', 'fewer cuts', 'the wide shot', 'a second take', 'warm colours', 'the original plan')
$tails = @('before the deadline.', 'every single week.', 'when the budget allows it.', 'and everyone can see that.', 'more than we expected.', 'after the long weekend.', 'in almost every case.', 'without any doubt.')

$script:seed = 20261202
function Next-Random([int]$n) {
    # 64-bit arithmetic: a 32-bit product would overflow to a floating-point number and lose the low bits.
    $script:seed = ([long]$script:seed * 1103515245 + 12345) % 2147483648
    return [int]($script:seed % $n)
}
function New-Sentence {
    return "$($subjects[(Next-Random $subjects.Count)]) $($verbs[(Next-Random $verbs.Count)]) $($objects[(Next-Random $objects.Count)]) $($tails[(Next-Random $tails.Count)])"
}

function Speak([string]$voice, [string]$text, [int]$rate) {
    $s = New-Object System.Speech.Synthesis.SpeechSynthesizer
    $s.SelectVoice($voice)
    $s.Rate = $rate
    $ms = New-Object System.IO.MemoryStream
    $s.SetOutputToAudioStream($ms, $format)
    $s.Speak($text)
    $s.Dispose()
    return , $ms.ToArray()
}

function Write-Wav([string]$path, [System.Collections.Generic.List[byte]]$pcm) {
    $f = [System.IO.File]::Create($path)
    $w = New-Object System.IO.BinaryWriter($f)
    $w.Write([System.Text.Encoding]::ASCII.GetBytes('RIFF')); $w.Write([int](36 + $pcm.Count))
    $w.Write([System.Text.Encoding]::ASCII.GetBytes('WAVEfmt ')); $w.Write([int]16); $w.Write([int16]1); $w.Write([int16]1)
    $w.Write([int]16000); $w.Write([int]32000); $w.Write([int16]2); $w.Write([int16]16)
    $w.Write([System.Text.Encoding]::ASCII.GetBytes('data')); $w.Write([int]$pcm.Count)
    $w.Write($pcm.ToArray())
    $w.Close()
}

# Builds one file from turns: each turn is a voice key and a number of sentences. Pauses between turns are
# 0.3–1.0 s, between sentences of one turn 0.2 s. Writes the WAV and its reference turns.
function Build([string]$name, [object[]]$turns) {
    $pcm = New-Object System.Collections.Generic.List[byte]
    $ref = @()
    foreach ($t in $turns) {
        $pause = 0.3 + (Next-Random 8) * 0.1
        $pcm.AddRange([byte[]]::new([int]($pause * 16000) * 2))
        for ($k = 0; $k -lt $t.n; $k++) {
            if ($k -gt 0) { $pcm.AddRange([byte[]]::new(3200 * 2)) }
            $bytes = Speak $voices[$t.v] (New-Sentence) ((Next-Random 5) - 2)
            # The reference marks where the voice is audible: the synthesiser's own silence at both ends of a
            # sentence is left out.
            $first = -1; $last = -1
            for ($i = 0; $i -lt $bytes.Length; $i += 2) {
                if ([math]::Abs([int][BitConverter]::ToInt16($bytes, $i)) -gt 300) { if ($first -lt 0) { $first = $i }; $last = $i }
            }
            if ($first -ge 0) {
                $ref += [ordered]@{
                    start = [math]::Round(($pcm.Count + $first) / 32000.0, 3)
                    end = [math]::Round(($pcm.Count + $last + 2) / 32000.0, 3)
                    speaker = $t.v
                }
            }
            $pcm.AddRange($bytes)
        }
    }
    $pcm.AddRange([byte[]]::new(16000 * 2))
    Write-Wav (Join-Path $Out "$name.wav") $pcm
    $json = [ordered]@{ file = "$name.wav"; voices = $voices; turns = $ref } | ConvertTo-Json -Depth 4
    [System.IO.File]::WriteAllText((Join-Path $Out "$name.json"), $json)
    Write-Output ("{0}: {1:N1} s, {2} sentences" -f $name, ($pcm.Count / 32000.0), $ref.Count)
}

# The DER fixture: turns alternate between A and B until about 10 minutes.
$turns = @()
$who = 'A'
for ($i = 0; $i -lt 58; $i++) {
    $turns += @{ v = $who; n = 1 + (Next-Random 4) }
    $who = if ($who -eq 'A') { 'B' } else { 'A' }
}
Build 'two-speakers' $turns

# The cross-file set: A in all three files.
Build 'file-a' @(@{ v = 'A'; n = 3 }, @{ v = 'B'; n = 2 }, @{ v = 'A'; n = 2 }, @{ v = 'B'; n = 3 }, @{ v = 'A'; n = 2 })
Build 'file-b' @(@{ v = 'C'; n = 3 }, @{ v = 'A'; n = 2 }, @{ v = 'C'; n = 2 }, @{ v = 'A'; n = 3 })
Build 'file-c' @(@{ v = 'A'; n = 4 }, @{ v = 'A'; n = 3 })
