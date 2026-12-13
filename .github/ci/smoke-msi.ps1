$ErrorActionPreference = 'Stop'
$packages = @(Get-ChildItem -File 'PatioCNC-*-windows-x86_64.msi')
if ($packages.Count -ne 1) { throw 'Expected exactly one PatioCNC MSI' }

$msi = $packages[0].FullName
$appDir = Join-Path $env:ProgramFiles 'PatioCNC'
$programs = [Environment]::GetFolderPath('CommonPrograms')
$shortcut = Join-Path $programs 'PatioCNC\PatioCNC.lnk'

function Invoke-Installer($operation, $logName) {
    $log = Join-Path $env:RUNNER_TEMP $logName
    $arguments = "$operation `"$msi`" /qn /norestart /L*v `"$log`""
    $process = Start-Process msiexec.exe -ArgumentList $arguments -Wait -PassThru
    if ($process.ExitCode -ne 0) {
        Get-Content -LiteralPath $log -Tail 35 -ErrorAction SilentlyContinue
        throw "Windows Installer $operation exited with $($process.ExitCode)"
    }
}

Invoke-Installer '/i' 'patiocnc-msi-install.log'
try {
    foreach ($name in 'PatioCNC.exe', 'README.md', 'LICENSE', 'THIRD-PARTY-LICENSES.txt') {
        if (-not (Test-Path -LiteralPath (Join-Path $appDir $name) -PathType Leaf)) {
            throw "Installation is missing $name"
        }
    }
    if (-not (Test-Path -LiteralPath $shortcut -PathType Leaf)) {
        throw 'Installation is missing its Start menu shortcut'
    }
    # the .patio file type: extension -> ProgId, which carries the document icon and an Open command that starts the exe
    $ext = Get-ItemProperty -LiteralPath 'HKLM:\Software\Classes\.patio' -ErrorAction SilentlyContinue
    if (-not $ext -or $ext.'(default)' -ne 'PatioCNC.Project') { throw '.patio is not registered to PatioCNC.Project' }
    $iconValue = (Get-ItemProperty -LiteralPath 'HKLM:\Software\Classes\PatioCNC.Project\DefaultIcon').'(default)'
    $iconFile = ($iconValue -replace '^"?([^",]+)"?(,\s*-?\d+)?$', '$1')
    if (-not (Test-Path -LiteralPath $iconFile -PathType Leaf) -or $iconFile -notlike '*patiocnc-document.ico') {
        throw "PatioCNC.Project has no installed document icon: $iconValue"
    }
    $command = (Get-ItemProperty -LiteralPath 'HKLM:\Software\Classes\PatioCNC.Project\shell\open\command').'(default)'
    if ($command -notlike '*PatioCNC.exe*"%1"*') { throw "PatioCNC.Project opens with an unexpected command: $command" }
    Write-Host ".patio -> PatioCNC.Project, icon $iconValue, open: $command"
} finally {
    Invoke-Installer '/x' 'patiocnc-msi-uninstall.log'
}

if ((Test-Path -LiteralPath (Join-Path $appDir 'PatioCNC.exe')) -or
    (Test-Path -LiteralPath $shortcut)) {
    throw 'Uninstall left the executable or Start menu shortcut behind'
}
if ((Test-Path -LiteralPath 'HKLM:\Software\Classes\.patio') -or
    (Test-Path -LiteralPath 'HKLM:\Software\Classes\PatioCNC.Project')) {
    throw 'Uninstall left the .patio file type registered'
}
