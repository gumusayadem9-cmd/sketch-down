param([string]$Package = 'dist')
$ErrorActionPreference = 'Stop'
$setup = Resolve-Path "$Package/SketchDown-Setup-x64.exe"
$portable = Resolve-Path "$Package/SketchDown-Portable.exe"
$dir = "$env:LOCALAPPDATA\Programs\SketchDown"
$exe = "$dir\SketchDown.exe"
if (Test-Path $dir) { throw 'Run only on a clean test machine' }
function Test-Window([string]$Path, [string]$Mode) {
    $env:SKETCHDOWN_GRAPHICS = $Mode
    $app = Start-Process -FilePath $Path -PassThru
    try {
        for ($n=0; $n -lt 45; $n++) {
            Start-Sleep 1
            $app.Refresh()
            if ($app.HasExited) { throw "$Mode exited: $($app.ExitCode)" }
            $ids = @($app.Id) + @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($app.Id)" | Select-Object -ExpandProperty ProcessId)
            foreach ($idToCheck in $ids) {
                $window = Get-Process -Id $idToCheck -ErrorAction SilentlyContinue
                if ($window -and $window.MainWindowHandle -and $window.Responding -and $window.MainWindowTitle -match ' — sketch-down$') {
                    Write-Host "$Mode window ready: $($window.Path)"
                    if ($Mode -eq 'software' -and $window.Id -eq $app.Id) { throw 'Mesa did not start' }
                    $null = $window.CloseMainWindow()
                    if (!$app.WaitForExit(15000) -or $app.ExitCode -ne 0) { throw 'Unclean shutdown' }
                    return
                }
            }
        }
        throw "No SketchDown drawing window in $Mode"
    } finally {
        if (!$app.HasExited) { $app.Kill($true) }
    }
}
$p = Start-Process $setup -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /LOG=install.log' -Wait -PassThru
if ($p.ExitCode -or !(Test-Path $exe)) { throw 'Install failed' }
try {
    if ((Get-FileHash $exe).Hash -ne (Get-FileHash $portable).Hash) { throw 'EXE mismatch' }
    Test-Window $exe 'auto'
    Test-Window $portable 'software'
} finally {
    $p = Start-Process "$dir\unins000.exe" -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru -Wait
    if ($p.ExitCode -or (Test-Path $exe)) { throw 'Uninstall failed' }
}
