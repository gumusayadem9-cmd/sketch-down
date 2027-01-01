$ErrorActionPreference = 'Stop'
$archive = Join-Path $env:RUNNER_TEMP 'mesa.7z'
$out = Join-Path $env:RUNNER_TEMP 'mesa'
New-Item -ItemType Directory -Force $out | Out-Null
$url = 'https://github.com/pal1000/mesa-dist-win/releases/download/26.3.3/mesa3d-26.3.3-release-mingw.7z'
Invoke-WebRequest -Uri $url -OutFile $archive
if ((Get-FileHash $archive).Hash -ne 'fd4038ac84d1e95b72675178c9fe02b92ae5eb8b8683d3bfe64c21704944e97e') {
    throw 'Unexpected Mesa archive'
}
7z e $archive "-o$out" -y 'x64/opengl32.dll' 'x64/libgallium_wgl.dll'
if ($LASTEXITCODE) { throw 'Mesa extraction failed' }
foreach ($dll in 'opengl32.dll','libgallium_wgl.dll') {
    $file = Join-Path $out $dll
    $src = [IO.File]::OpenRead($file)
    $dst = [IO.File]::Create("$file.gz")
    $gzip = [IO.Compression.GZipStream]::new($dst,[IO.Compression.CompressionMode]::Compress)
    try { $src.CopyTo($gzip) } finally { $gzip.Dispose(); $dst.Dispose(); $src.Dispose() }
}
"MESA_BUNDLE=$out" >> $env:GITHUB_ENV
