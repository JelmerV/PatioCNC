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
    $before = @(Get-Process -Name PatioCNC -ErrorAction SilentlyContinue).Id
    $process = Start-Process msiexec.exe -ArgumentList $arguments -Wait -PassThru
    $started = Get-Process -Name PatioCNC -ErrorAction SilentlyContinue | Where-Object { $_.Id -notin $before }
    if ($started) { throw "Silent $operation launched PatioCNC" }
    if ($process.ExitCode -ne 0) {
        Get-Content -LiteralPath $log -Tail 35 -ErrorAction SilentlyContinue
        throw "Windows Installer $operation exited with $($process.ExitCode)"
    }
}

# The icon the Windows shell shows for a path, as 32-bit pixels. Comparing it with the shell's icon for the .ico itself proves
# what a person sees; a registry value or a file that merely exists does not.
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace Smoke -Name Shell -MemberDefinition @'
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct SHFILEINFO {
    public IntPtr hIcon; public int iIcon; public uint dwAttributes;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string szDisplayName;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 80)] public string szTypeName;
}
[DllImport("shell32.dll", CharSet = CharSet.Unicode)]
public static extern IntPtr SHGetFileInfo(string path, uint attributes, ref SHFILEINFO info, uint size, uint flags);
[DllImport("user32.dll")]
public static extern bool DestroyIcon(IntPtr icon);
'@
function Get-ShellIconPixels($path) {
    $info = New-Object Smoke.Shell+SHFILEINFO
    $SHGFI_ICON = 0x100
    [void][Smoke.Shell]::SHGetFileInfo($path, 0, [ref]$info, [Runtime.InteropServices.Marshal]::SizeOf($info), $SHGFI_ICON)
    if ($info.hIcon -eq [IntPtr]::Zero) { throw "Windows has no icon for $path" }
    $bitmap = New-Object System.Drawing.Bitmap 32, 32
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.Clear([System.Drawing.Color]::White)
    $graphics.DrawIcon([System.Drawing.Icon]::FromHandle($info.hIcon), (New-Object System.Drawing.Rectangle 0, 0, 32, 32))
    $graphics.Dispose()
    [void][Smoke.Shell]::DestroyIcon($info.hIcon)
    foreach ($y in 0..31) { foreach ($x in 0..31) { $c = $bitmap.GetPixel($x, $y); $c.R; $c.G; $c.B } }
}
function Test-ShellIcon($what, $path, $ico) {
    $shown = @(Get-ShellIconPixels $path)
    $wanted = @(Get-ShellIconPixels (Resolve-Path -LiteralPath $ico).Path)
    $isLink = $path -like '*.lnk'
    $sum = 0
    $count = 0
    for ($i = 0; $i -lt $wanted.Count; $i++) {
        # Windows draws its arrow over the lower left quarter of a shortcut's icon
        $pixel = [Math]::Floor($i / 3)
        if ($isLink -and $pixel -ge 16 * 32 -and $pixel % 32 -lt 16) { continue }
        $sum += [Math]::Abs($shown[$i] - $wanted[$i])
        $count++
    }
    $difference = $sum / $count
    Write-Host ('{0}: icon differs from {1} by {2:N1} of 255' -f $what, $ico, $difference)
    if ($difference -gt 8) { "$what does not show $ico" }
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

    $project = Join-Path $env:RUNNER_TEMP 'icon.patio'
    Set-Content -LiteralPath $project -Value ''
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    Write-Host "shortcut target: $($link.TargetPath), icon: $($link.IconLocation)"
    $entry = Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' |
        Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'PatioCNC' }
    # Windows Installer keeps a copy of ARPPRODUCTICON and names it in its own product data, not in the entry's DisplayIcon
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $entryIcon = if ($entry) { "$($installer.ProductInfo($entry.PSChildName, 'ProductIcon'))" -replace ',\s*-?\d+$', '' }
    Write-Host "Installed apps: $(@($entry).Count) entry, icon: $entryIcon"
    $wrong = @(
        Test-ShellIcon 'PatioCNC.exe' (Join-Path $appDir 'PatioCNC.exe') 'assets/patiocnc.ico'
        Test-ShellIcon 'The Start menu shortcut' $shortcut 'assets/patiocnc.ico'
        if (-not $entryIcon -or -not (Test-Path -LiteralPath $entryIcon -PathType Leaf)) {
            "Installed apps has no icon file: '$entryIcon'"
        } elseif ((Get-FileHash -LiteralPath $entryIcon).Hash -ne (Get-FileHash -LiteralPath 'assets/patiocnc.ico').Hash) {
            "Installed apps shows another icon: $entryIcon"
        }
        Test-ShellIcon 'A .patio file' $project 'assets/patiocnc-document.ico'
    )
    if ($wrong) { throw ($wrong -join '; ') }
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
