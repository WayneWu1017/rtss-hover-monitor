# Writes about 1.2 GB to a temp file, then deletes it. Used to check the AI write monitor:
# add a rule for powershell.exe (or cmd.exe for the "spawned" case) and set the limit to 1 GB.
# The pauses give the once-a-second sampler time to see the process.
$f = Join-Path $env:TEMP "hm-write-test.bin"
$buf = New-Object byte[] (64MB)
Start-Sleep 3
$s = [IO.File]::Create($f)
try {
    1..19 | ForEach-Object { $s.Write($buf, 0, $buf.Length) }
} finally {
    $s.Close()
}
Start-Sleep 5
"WriteTransferCount GB: {0:N2}" -f ((Get-CimInstance Win32_Process -Filter "ProcessId=$PID").WriteTransferCount / 1GB)
Remove-Item $f
Start-Sleep 5
