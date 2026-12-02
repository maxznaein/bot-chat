param([string]$Pdf, [string]$Out, [int]$Width = 1300, [int]$Max = 150)
$ErrorActionPreference = 'Stop'
try {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
    $asTaskAction = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' })[0]
    function Await($op, $type) { $t = $asTaskGeneric.MakeGenericMethod($type).Invoke($null, @($op)); $t.Wait(-1) | Out-Null; $t.Result }
    [void][Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
    [void][Windows.Data.Pdf.PdfDocument, Windows.Data.Pdf, ContentType = WindowsRuntime]
    [void][Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Storage.Streams, ContentType = WindowsRuntime]
    New-Item -ItemType Directory -Force -Path $Out | Out-Null
    $file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($Pdf)) ([Windows.Storage.StorageFile])
    $doc = Await ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument])
    $n = [Math]::Min([int]$doc.PageCount, $Max)
    Set-Content -Path (Join-Path $Out 'pages.txt') -Value $n -Encoding ascii
    for ($i = 0; $i -lt $n; $i++) {
        $page = $doc.GetPage($i)
        $stream = New-Object Windows.Storage.Streams.InMemoryRandomAccessStream
        $opts = New-Object Windows.Data.Pdf.PdfPageRenderOptions
        $opts.DestinationWidth = $Width
        $task = $asTaskAction.Invoke($null, @($page.RenderToStreamAsync($stream, $opts)))
        $task.Wait(-1) | Out-Null
        $in = [System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($stream.GetInputStreamAt(0))
        $tmp = Join-Path $Out ("p{0}.tmp" -f $i)
        $fs = [System.IO.File]::Create($tmp)
        $in.CopyTo($fs); $fs.Close(); $in.Close()
        Move-Item -Force $tmp (Join-Path $Out ("p{0}.png" -f $i))
    }
    Set-Content -Path (Join-Path $Out 'done.txt') -Value 'ok' -Encoding ascii
} catch {
    New-Item -ItemType Directory -Force -Path $Out | Out-Null
    Set-Content -Path (Join-Path $Out 'error.txt') -Value ($_.Exception.Message) -Encoding utf8
}
# End the process cleanly (letting PowerShell tidy up the Windows objects crashes it).
[System.Diagnostics.Process]::GetCurrentProcess().Kill()
